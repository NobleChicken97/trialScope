//! Random access to the document store records.
//!
//! `docs.jsonl.zst` holds one JSON record per line and the document id is the
//! line number. Keeping every raw record in memory made the server's RSS grow
//! linearly with the registry (~700 MB of decompressed JSON at 100k studies),
//! so the server now keeps only a small offset table and reads a record back
//! when it needs one: trial detail, the snippet of a search hit, or the
//! country filter.
//!
//! Two backends:
//!
//! - [`Mode::Indexed`]: the store is decompressed once at load into a private
//!   temporary file while each record's byte range is recorded. A request
//!   reads its record with one positioned read, so detail latency does not
//!   depend on the registry size. The temporary file costs the decompressed
//!   store size in disk and is removed when the state is dropped.
//! - [`Mode::Stream`]: no sidecar. A request re-opens the compressed store and
//!   decodes records until the wanted document id, which is O(n) per request -
//!   the low-disk fallback for hosts that cannot spare the sidecar space.
//!
//! Corrupt input is rejected while loading: the caller parses every line as
//! JSON before it is stored, invalid UTF-8 fails the line read, and a
//! truncated zstd frame fails the decoder.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Document store file name inside the store directory.
pub const STORE_FILE: &str = "docs.jsonl.zst";

/// Environment variable selecting the record backend (`indexed` or `stream`).
pub const RECORD_MODE_ENV: &str = "BROWS_PRIV_RECORD_MODE";

/// Environment variable overriding the directory of the temporary sidecar.
pub const RECORD_DIR_ENV: &str = "BROWS_PRIV_RECORD_DIR";

/// Distinguishes sidecar files of concurrent server processes and loads.
static SIDECAR_SEQ: AtomicU64 = AtomicU64::new(0);

/// How records are read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Decompressed sidecar plus an offset table: O(1) reads.
    Indexed,
    /// Re-decode the compressed store per request: O(n) reads.
    Stream,
}

impl Mode {
    /// Parses a mode name; unknown names fall back to [`Mode::Indexed`].
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "stream" => Self::Stream,
            _ => Self::Indexed,
        }
    }

    /// Mode requested by [`RECORD_MODE_ENV`], [`Mode::Indexed`] when unset.
    #[must_use]
    pub fn from_env() -> Self {
        std::env::var(RECORD_MODE_ENV).map_or(Self::Indexed, |value| Self::parse(&value))
    }
}

/// Errors raised while building or reading the record store.
#[derive(Debug)]
pub enum RecordError {
    /// A file could not be read or written.
    Io(io::Error),
    /// A stored record is not valid UTF-8.
    Utf8(std::string::FromUtf8Error),
    /// The offset table does not cover the requested document id.
    Missing(u32),
}

impl fmt::Display for RecordError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "record store io error: {error}"),
            Self::Utf8(error) => write!(formatter, "record store is not UTF-8: {error}"),
            Self::Missing(id) => write!(formatter, "record {id} is not in the store"),
        }
    }
}

impl std::error::Error for RecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Utf8(error) => Some(error),
            Self::Missing(_) => None,
        }
    }
}

impl From<io::Error> for RecordError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// One positioned read of `buf.len()` bytes at `offset`.
#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;

    file.read_exact_at(buf, offset)
}

/// One positioned read of `buf.len()` bytes at `offset`.
#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;

    let mut done = 0;
    while done < buf.len() {
        let read = file.seek_read(&mut buf[done..], offset + done as u64)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        done += read;
    }
    Ok(())
}

/// Read-only handle on the document store.
pub struct RecordStore {
    /// Compressed store file (stream mode reads it, indexed mode re-derives
    /// nothing from it after load).
    source: PathBuf,
    /// How records are read back.
    mode: Mode,
    /// Decompressed sidecar and byte range of every record.
    sidecar: Option<Sidecar>,
    /// Number of records.
    len: usize,
}

/// Decompressed records file plus the byte range of each record.
struct Sidecar {
    /// Open handle on the decompressed records.
    data: File,
    /// Start offset of every record; `offsets[len]` is the file length.
    offsets: Vec<u64>,
    /// Path of the file, removed on drop.
    path: PathBuf,
}

impl fmt::Debug for RecordStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RecordStore")
            .field("source", &self.source)
            .field("mode", &self.mode)
            .field("records", &self.len)
            .finish_non_exhaustive()
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Sidecar {
    /// Hands the decompressed pages back to the kernel after startup.
    ///
    /// The sidecar is read with one positioned read per trial detail or
    /// snippet, so its pages are not needed until a request asks for a
    /// record; keeping 4 GiB of them resident on an 8 GiB host evicts the
    /// posting pages the search path needs. The file is flushed first because
    /// Linux does not discard dirty pages. Best effort: the advice is a
    /// performance hint, record contents and the [`Mode`] contract are
    /// unchanged, and a failure only means the pages stay cached.
    fn release_pages(&self) {
        let _ = self.data.sync_data();
        release_file_pages(&self.data);
    }
}

/// Advises the kernel that the file's page cache is no longer needed.
#[cfg(unix)]
fn release_file_pages(file: &File) {
    use std::os::fd::AsRawFd;

    // SAFETY: `posix_fadvise` takes a valid file descriptor and integer
    // advice; it cannot invalidate the descriptor or the file contents. The
    // call only marks clean pages reclaimable, so a record read afterwards
    // re-populates them from the still-open (unlinked) file.
    #[allow(unsafe_code)]
    let result = unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    let _ = result;
}

/// Advises the kernel that the file's page cache is no longer needed.
#[cfg(not(unix))]
fn release_file_pages(_file: &File) {}

/// Builds the record store while the caller streams the decompressed lines.
///
/// The caller pushes every accepted (non-empty, valid JSON) record in document
/// id order and then calls [`RecordStoreBuilder::finish`].
pub struct RecordStoreBuilder {
    /// Compressed store file the records came from.
    source: PathBuf,
    /// Selected backend.
    mode: Mode,
    /// Sidecar being written, in indexed mode.
    sidecar: Option<Sidecar>,
    /// Bytes written to the sidecar so far.
    written: u64,
    /// Records pushed so far.
    len: usize,
}

impl RecordStoreBuilder {
    /// Starts a builder for the store at `store_dir`.
    ///
    /// # Errors
    ///
    /// Returns [`RecordError::Io`] when the temporary sidecar cannot be
    /// created in indexed mode; callers may retry with [`Mode::Stream`].
    pub fn new(store_dir: &Path, mode: Mode) -> Result<Self, RecordError> {
        let source = store_dir.join(STORE_FILE);
        let sidecar = match mode {
            Mode::Indexed => Some(create_sidecar()?),
            Mode::Stream => None,
        };
        Ok(Self {
            source,
            mode,
            sidecar,
            written: 0,
            len: 0,
        })
    }

    /// Appends one record (without its trailing newline).
    ///
    /// # Errors
    ///
    /// Returns [`RecordError::Io`] when the sidecar cannot be written.
    pub fn push(&mut self, record: &str) -> Result<(), RecordError> {
        if let Some(sidecar) = &mut self.sidecar {
            let length = u64::try_from(record.len())
                .map_err(|_| RecordError::Io(io::ErrorKind::InvalidInput.into()))?;
            sidecar.offsets.push(self.written);
            sidecar.data.write_all(record.as_bytes())?;
            self.written += length;
        }
        self.len += 1;
        Ok(())
    }

    /// Seals the store.
    ///
    /// # Errors
    ///
    /// Returns [`RecordError::Io`] when the sidecar cannot be flushed.
    pub fn finish(mut self) -> Result<RecordStore, RecordError> {
        if let Some(sidecar) = &mut self.sidecar {
            sidecar.data.flush()?;
            sidecar.offsets.push(self.written);
            sidecar.release_pages();
        }
        Ok(RecordStore {
            source: self.source,
            mode: self.mode,
            sidecar: self.sidecar.take(),
            len: self.len,
        })
    }
}

/// Creates the private decompressed sidecar file.
fn create_sidecar() -> Result<Sidecar, RecordError> {
    let directory = std::env::var_os(RECORD_DIR_ENV).map_or_else(std::env::temp_dir, PathBuf::from);
    std::fs::create_dir_all(&directory)?;
    // A crashed earlier process can leave its file behind under the same
    // pid; try a few sequence numbers before giving up.
    let mut last_error = None;
    for _ in 0..16 {
        let sequence = SIDECAR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(
            "browspriv-records-{}-{sequence}.jsonl",
            std::process::id()
        ));
        match OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
        {
            Ok(data) => {
                // On Unix, unlink at once: the open handle keeps the data
                // alive, and even a SIGKILL frees it, so restarts cannot leak
                // sidecar files. Windows cannot remove an open file; its Drop
                // impl removes the path when the state is dropped.
                #[cfg(unix)]
                let _ = std::fs::remove_file(&path);
                return Ok(Sidecar {
                    data,
                    offsets: Vec::new(),
                    path,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last_error = Some(error),
            Err(error) => return Err(error.into()),
        }
    }
    Err(last_error
        .unwrap_or_else(|| io::ErrorKind::AlreadyExists.into())
        .into())
}

impl RecordStore {
    /// Number of records in the store.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the store holds no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Backend in use.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Heap bytes retained by the store: the offset table plus the handle.
    ///
    /// The decompressed records live in a file, not in memory, so this is
    /// bounded by eight bytes per document.
    #[must_use]
    pub fn retained_bytes(&self) -> usize {
        let offsets = self.sidecar.as_ref().map_or(0, |sidecar| {
            sidecar.offsets.capacity() * std::mem::size_of::<u64>()
        });
        offsets + std::mem::size_of::<Self>()
    }

    /// Record `doc_id`, or `None` when it is out of range.
    ///
    /// # Errors
    ///
    /// Returns [`RecordError`] when the sidecar or compressed store cannot be
    /// read or a record is not valid UTF-8.
    pub fn get(&self, doc_id: u32) -> Result<Option<String>, RecordError> {
        let index = usize::try_from(doc_id).map_err(|_| RecordError::Missing(doc_id))?;
        if index >= self.len {
            return Ok(None);
        }
        match &self.sidecar {
            Some(sidecar) => {
                let start = sidecar.offsets[index];
                let end = sidecar.offsets[index + 1];
                let length =
                    usize::try_from(end - start).map_err(|_| RecordError::Missing(doc_id))?;
                let mut buffer = vec![0_u8; length];
                read_at(&sidecar.data, &mut buffer, start)?;
                Ok(Some(String::from_utf8(buffer).map_err(RecordError::Utf8)?))
            }
            None => self.stream_get(index),
        }
    }

    /// Re-decodes the compressed store up to record `index`.
    fn stream_get(&self, index: usize) -> Result<Option<String>, RecordError> {
        let decoder = zstd::stream::read::Decoder::new(File::open(&self.source)?)?;
        let reader = BufReader::new(decoder);
        let mut position = 0;
        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if position == index {
                return Ok(Some(line));
            }
            position += 1;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write as _;

    use super::{Mode, RecordError, RecordStoreBuilder};
    use crate::state::StateError;

    /// Writes `records` as a zstd-compressed JSONL store under `dir`.
    fn write_store(dir: &std::path::Path, records: &[&str]) {
        std::fs::create_dir_all(dir).expect("store directory");
        let mut encoder = zstd::stream::write::Encoder::new(
            File::create(dir.join(super::STORE_FILE)).expect("store file"),
            3,
        )
        .expect("zstd encoder");
        for record in records {
            writeln!(encoder, "{record}").expect("record written");
        }
        encoder.finish().expect("zstd finish");
    }

    /// Builds a store from `records` in `mode`.
    fn build(dir: &std::path::Path, mode: Mode) -> super::RecordStore {
        let mut builder = RecordStoreBuilder::new(dir, mode).expect("builder");
        for record in [
            "{\"nct_id\":\"A\"}",
            "{\"nct_id\":\"B\"}",
            "{\"nct_id\":\"C\"}",
        ] {
            builder.push(record).expect("record");
        }
        builder.finish().expect("store")
    }

    #[test]
    fn indexed_reads_every_record_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_store(dir.path(), &["{\"nct_id\":\"A\"}"]);
        let store = build(dir.path(), Mode::Indexed);
        assert_eq!(store.len(), 3);
        assert_eq!(
            store.get(0).expect("record"),
            Some("{\"nct_id\":\"A\"}".to_owned())
        );
        assert_eq!(
            store.get(2).expect("record"),
            Some("{\"nct_id\":\"C\"}".to_owned())
        );
        assert_eq!(store.get(3).expect("out of range"), None);
        assert!(
            store.retained_bytes() < 4096,
            "offsets dominate the footprint"
        );
    }

    #[test]
    fn stream_reads_every_record_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_store(
            dir.path(),
            &[
                "{\"nct_id\":\"A\"}",
                "",
                "{\"nct_id\":\"B\"}",
                "{\"nct_id\":\"C\"}",
            ],
        );
        let store = build(dir.path(), Mode::Stream);
        assert_eq!(store.mode(), Mode::Stream);
        assert_eq!(
            store.get(1).expect("record"),
            Some("{\"nct_id\":\"B\"}".to_owned())
        );
        assert_eq!(store.get(3).expect("out of range"), None);
    }

    #[test]
    fn a_missing_store_file_is_an_io_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_store(dir.path(), &["{\"nct_id\":\"A\"}"]);
        let store = build(dir.path(), Mode::Stream);
        std::fs::remove_file(dir.path().join(super::STORE_FILE)).expect("remove store");
        assert!(matches!(store.get(0), Err(RecordError::Io(_))));
    }

    #[test]
    fn mode_names_parse() {
        assert_eq!(Mode::parse("stream"), Mode::Stream);
        assert_eq!(Mode::parse("INDEXED"), Mode::Indexed);
        assert_eq!(Mode::parse("nonsense"), Mode::Indexed);
    }

    /// The state error type converts from the record error.
    #[test]
    fn state_error_wraps_record_errors() {
        let error: StateError = RecordError::Missing(7).into();
        assert!(error.to_string().contains("record 7"));
    }
}
