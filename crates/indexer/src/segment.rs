//! Immutable segment format v1: the writer, the checksum and the manifest.
//!
//! A segment is one directory containing [`SEGMENT_FILE`] (the immutable data
//! file) and [`MANIFEST_FILE`] (deterministic metadata). The data file is a
//! sequence of little-endian sections:
//!
//! ```text
//! [header]      16 bytes
//!   0  magic "BPVS" (4 bytes)
//!   4  format version u32
//!   8  flags u32 (must be zero in v1)
//!  12  document count u32
//! [dictionary]  one entry per term, sorted by term bytes:
//!   term length u32, term bytes (UTF-8),
//!   posting offset u64, posting length u64, document frequency u32
//!   (the posting offset is relative to the start of the postings section)
//! [postings]    one encoded posting list per dictionary entry, in dictionary
//!               order (format v1, see [`crate::postings`])
//! [block meta]  one entry per 128-posting block, in dictionary and posting
//!               order: first doc id u32, byte offset u64 (relative to the
//!               term's posting list), max score f32
//! [footer]      60 bytes
//!   0  magic "BPVF" (4 bytes)
//!   4  dictionary offset u64
//!  12  dictionary length u64
//!  20  postings offset u64
//!  28  postings length u64
//!  36  block meta offset u64
//!  44  block meta length u64
//!  52  term count u32
//!  56  CRC-32 of every byte before the footer u32
//! ```
//!
//! The checksum is CRC-32/IEEE (the reflected `0xEDB88320` polynomial used by
//! zlib and PNG) over the header and all three sections; the footer itself is
//! validated structurally instead. Writing the same terms in the same order
//! produces byte-identical files: there are no timestamps anywhere.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::postings::{BlockMeta, DecodeError, encode_blocks};

/// Magic bytes at the start of a segment data file.
pub const SEGMENT_MAGIC: [u8; 4] = *b"BPVS";

/// Magic bytes at the start of a segment footer.
pub const FOOTER_MAGIC: [u8; 4] = *b"BPVF";

/// The segment format version this build writes and reads.
pub const FORMAT_VERSION: u32 = 1;

/// Name of the segment data file inside a segment directory.
pub const SEGMENT_FILE: &str = "segment.bpvs";

/// Name of the manifest file inside a segment directory.
pub const MANIFEST_FILE: &str = "manifest.txt";

/// Size in bytes of the fixed segment header.
pub const HEADER_SIZE: usize = 16;

/// Size in bytes of the fixed segment footer.
pub const FOOTER_SIZE: usize = 60;

/// Size in bytes of one serialized block metadata entry.
pub const BLOCK_META_SIZE: usize = 16;

/// Identity line of the manifest format.
const MANIFEST_FORMAT: &str = "browspriv-segment-manifest";

/// The reflected CRC-32 polynomial used by IEEE 802.3 (zlib, PNG).
const CRC32_POLYNOMIAL: u32 = 0xEDB8_8320;

/// Errors returned by the segment writer and reader.
///
/// Reading never panics: every malformed input is reported through one of
/// these variants, and a checksum mismatch is always a hard error.
#[derive(Debug)]
pub enum SegmentError {
    /// An underlying filesystem operation failed.
    Io(io::Error),
    /// The data file does not start with [`SEGMENT_MAGIC`].
    BadMagic {
        /// The four bytes that were found instead.
        found: [u8; 4],
    },
    /// The footer does not start with [`FOOTER_MAGIC`].
    BadFooterMagic,
    /// The file declares a format version this build does not understand.
    UnsupportedVersion {
        /// The version found in the file.
        found: u32,
        /// The version this build supports ([`FORMAT_VERSION`]).
        supported: u32,
    },
    /// The header declares flags this build does not understand.
    UnsupportedFlags(u32),
    /// The file ends before a fixed-size structure or section is complete.
    Truncated,
    /// A structural invariant of the layout does not hold.
    Corrupt(&'static str),
    /// The stored checksum does not match the content.
    ChecksumMismatch {
        /// The checksum stored in the footer.
        expected: u32,
        /// The checksum computed over the content.
        computed: u32,
    },
    /// The manifest is missing or malformed.
    Manifest(&'static str),
    /// A posting list failed to decode.
    Decode(DecodeError),
}

impl fmt::Display for SegmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::BadMagic { found } => {
                write!(f, "bad segment magic {found:?}, expected {SEGMENT_MAGIC:?}")
            }
            Self::BadFooterMagic => f.write_str("bad segment footer magic"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "unsupported segment format version {found}, this build supports {supported}"
            ),
            Self::UnsupportedFlags(flags) => write!(f, "unsupported segment flags {flags:#x}"),
            Self::Truncated => f.write_str("segment file is truncated"),
            Self::Corrupt(reason) => write!(f, "corrupt segment: {reason}"),
            Self::ChecksumMismatch { expected, computed } => write!(
                f,
                "segment checksum mismatch: stored {expected:#010x}, computed {computed:#010x}"
            ),
            Self::Manifest(reason) => write!(f, "corrupt segment manifest: {reason}"),
            Self::Decode(error) => write!(f, "posting decode error: {error}"),
        }
    }
}

impl std::error::Error for SegmentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Decode(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for SegmentError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<DecodeError> for SegmentError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}

/// Returns the lazily built CRC-32 lookup table.
fn crc32_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (index, slot) in table.iter_mut().enumerate() {
            let mut crc = u32::try_from(index).expect("CRC table index is below 256");
            for _ in 0..8 {
                crc = if crc & 1 == 0 {
                    crc >> 1
                } else {
                    (crc >> 1) ^ CRC32_POLYNOMIAL
                };
            }
            *slot = crc;
        }
        table
    })
}

/// Computes the CRC-32 checksum (IEEE 802.3) of `bytes`.
///
/// This is the reflected CRC-32 used by zlib and PNG: polynomial
/// `0xEDB88320`, initial value `0xFFFFFFFF`, final XOR `0xFFFFFFFF`.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let table = crc32_table();
    let mut crc = u32::MAX;
    for &byte in bytes {
        let index = usize::from(byte ^ crc.to_le_bytes()[0]);
        crc = (crc >> 8) ^ table[index];
    }
    crc ^ u32::MAX
}

/// Creation parameters for a new segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentMeta {
    /// Number of documents the segment covers; posting doc ids must be below it.
    pub doc_count: u32,
    /// Segment format version to write; must equal [`FORMAT_VERSION`].
    pub format_version: u32,
}

impl SegmentMeta {
    /// Creates metadata for the current format version.
    #[must_use]
    pub const fn new(doc_count: u32) -> Self {
        Self {
            doc_count,
            format_version: FORMAT_VERSION,
        }
    }
}

/// Deterministic metadata stored beside a segment data file.
///
/// The manifest is descriptive: readers validate the data file through its
/// footer checksum, not through the manifest. It exists so an index version
/// pointer and humans can see what a segment contains without opening it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentManifest {
    /// Segment format version.
    pub format_version: u32,
    /// Header flags (zero in v1).
    pub flags: u32,
    /// Number of documents covered by the segment.
    pub doc_count: u32,
    /// Number of terms in the dictionary.
    pub term_count: u32,
    /// Number of 128-posting blocks in the block metadata section.
    pub block_count: u64,
    /// Size of the data file in bytes.
    pub data_size: u64,
    /// CRC-32 of the data file content (everything before the footer).
    pub data_crc32: u32,
    /// Size of the dictionary section in bytes.
    pub dictionary_size: u64,
    /// Size of the postings section in bytes.
    pub postings_size: u64,
    /// Size of the block metadata section in bytes.
    pub block_meta_size: u64,
}

impl SegmentManifest {
    /// Renders the manifest as deterministic `key=value` text.
    #[must_use]
    pub fn render(&self) -> String {
        let Self {
            format_version,
            flags,
            doc_count,
            term_count,
            block_count,
            data_size,
            data_crc32,
            dictionary_size,
            postings_size,
            block_meta_size,
        } = *self;
        format!(
            "format={MANIFEST_FORMAT}\n\
             format_version={format_version}\n\
             flags={flags}\n\
             doc_count={doc_count}\n\
             term_count={term_count}\n\
             block_count={block_count}\n\
             data_file={SEGMENT_FILE}\n\
             data_size={data_size}\n\
             data_crc32=0x{data_crc32:08x}\n\
             dictionary_size={dictionary_size}\n\
             postings_size={postings_size}\n\
             block_meta_size={block_meta_size}\n"
        )
    }

    /// Parses manifest text produced by [`SegmentManifest::render`].
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Manifest`] for a missing, duplicated or
    /// malformed key.
    pub fn parse(text: &str) -> Result<Self, SegmentError> {
        let mut fields = BTreeMap::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(SegmentError::Manifest("line without '='"));
            };
            if fields.insert(key, value).is_some() {
                return Err(SegmentError::Manifest("duplicate manifest key"));
            }
        }

        let format = take_field(&mut fields, "format")?;
        if format != MANIFEST_FORMAT {
            return Err(SegmentError::Manifest("unknown manifest format"));
        }
        let data_file = take_field(&mut fields, "data_file")?;
        if data_file != SEGMENT_FILE {
            return Err(SegmentError::Manifest("unexpected data file name"));
        }
        let manifest = Self {
            format_version: parse_u32_field(take_field(&mut fields, "format_version")?)?,
            flags: parse_u32_field(take_field(&mut fields, "flags")?)?,
            doc_count: parse_u32_field(take_field(&mut fields, "doc_count")?)?,
            term_count: parse_u32_field(take_field(&mut fields, "term_count")?)?,
            block_count: parse_u64_field(take_field(&mut fields, "block_count")?)?,
            data_size: parse_u64_field(take_field(&mut fields, "data_size")?)?,
            data_crc32: parse_crc32_field(take_field(&mut fields, "data_crc32")?)?,
            dictionary_size: parse_u64_field(take_field(&mut fields, "dictionary_size")?)?,
            postings_size: parse_u64_field(take_field(&mut fields, "postings_size")?)?,
            block_meta_size: parse_u64_field(take_field(&mut fields, "block_meta_size")?)?,
        };
        if !fields.is_empty() {
            return Err(SegmentError::Manifest("unknown manifest key"));
        }
        Ok(manifest)
    }

    /// Reads and parses the manifest of the segment directory `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Io`] when the file cannot be read and
    /// [`SegmentError::Manifest`] when its content is malformed.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, SegmentError> {
        let text = fs::read_to_string(dir.as_ref().join(MANIFEST_FILE))?;
        Self::parse(&text)
    }
}

/// Removes `key` from parsed manifest fields.
fn take_field<'a>(
    fields: &mut BTreeMap<&'a str, &'a str>,
    key: &str,
) -> Result<&'a str, SegmentError> {
    fields
        .remove(key)
        .ok_or(SegmentError::Manifest("missing manifest key"))
}

/// Parses a manifest `u32` value.
fn parse_u32_field(value: &str) -> Result<u32, SegmentError> {
    value
        .parse()
        .map_err(|_| SegmentError::Manifest("invalid u32 in manifest"))
}

/// Parses a manifest `u64` value.
fn parse_u64_field(value: &str) -> Result<u64, SegmentError> {
    value
        .parse()
        .map_err(|_| SegmentError::Manifest("invalid u64 in manifest"))
}

/// Parses a manifest `0x`-prefixed CRC-32 value.
fn parse_crc32_field(value: &str) -> Result<u32, SegmentError> {
    let digits = value
        .strip_prefix("0x")
        .ok_or(SegmentError::Manifest("CRC-32 must be 0x-prefixed"))?;
    u32::from_str_radix(digits, 16)
        .map_err(|_| SegmentError::Manifest("invalid CRC-32 in manifest"))
}

/// Summary of a finished segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentSummary {
    /// Segment format version.
    pub format_version: u32,
    /// Number of documents covered by the segment.
    pub doc_count: u32,
    /// Number of terms written.
    pub term_count: u32,
    /// Number of 128-posting blocks written.
    pub block_count: u64,
    /// Size of the data file in bytes.
    pub data_size: u64,
    /// CRC-32 of the data file content.
    pub data_crc32: u32,
}

/// One term accumulated by the writer.
struct WriterTerm {
    term: String,
    posting_offset: u64,
    posting_len: u64,
    doc_freq: u32,
}

/// Streaming writer for one immutable segment directory.
///
/// Terms must be added in strictly increasing byte order and all posting
/// lists are buffered in memory; [`SegmentWriter::finish`] writes the data
/// file and the manifest in one pass.
#[allow(clippy::module_name_repetitions)]
pub struct SegmentWriter {
    /// Directory that receives the segment files.
    dir: PathBuf,
    /// Creation parameters.
    meta: SegmentMeta,
    /// Dictionary entries in insertion order (already sorted by term).
    entries: Vec<WriterTerm>,
    /// Concatenated encoded posting lists.
    postings: Vec<u8>,
    /// Block metadata for every term, in dictionary order.
    blocks: Vec<BlockMeta>,
    /// Last term added, to enforce strict ordering.
    last_term: Option<String>,
}

impl SegmentWriter {
    /// Creates a writer for the segment directory `dir`.
    ///
    /// The directory is created if it does not exist. Existing segment files
    /// are overwritten by [`SegmentWriter::finish`].
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::UnsupportedVersion`] when
    /// `meta.format_version` is not [`FORMAT_VERSION`], and
    /// [`SegmentError::Io`] when the directory cannot be created.
    pub fn create(dir: impl AsRef<Path>, meta: SegmentMeta) -> Result<Self, SegmentError> {
        if meta.format_version != FORMAT_VERSION {
            return Err(SegmentError::UnsupportedVersion {
                found: meta.format_version,
                supported: FORMAT_VERSION,
            });
        }
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            meta,
            entries: Vec::new(),
            postings: Vec::new(),
            blocks: Vec::new(),
            last_term: None,
        })
    }

    /// Adds one term and its posting list.
    ///
    /// `postings` must be strictly increasing by doc id, every doc id must be
    /// below [`SegmentMeta::doc_count`], and terms must be added in strictly
    /// increasing byte order.
    ///
    /// # Panics
    ///
    /// Panics when a term is not in strictly increasing byte order, when the
    /// posting doc ids are not strictly increasing, or when a doc id is not
    /// below the segment's document count.
    #[track_caller]
    pub fn add_term(&mut self, term: &str, postings: &[(u32, u32)]) {
        if let Some(previous) = &self.last_term {
            assert!(
                previous.as_str() < term,
                "terms must be added in strictly increasing byte order, got {previous:?} then {term:?}"
            );
        }
        let mut previous_doc = None;
        for &(doc_id, _tf) in postings {
            assert!(
                doc_id < self.meta.doc_count,
                "doc id {doc_id} is not below doc_count {}",
                self.meta.doc_count
            );
            if let Some(previous) = previous_doc {
                assert!(
                    doc_id > previous,
                    "posting doc ids must strictly increase, got {previous} then {doc_id}"
                );
            }
            previous_doc = Some(doc_id);
        }

        let posting_offset = u64::try_from(self.postings.len()).expect("postings size fits u64");
        let (encoded, index) = encode_blocks(postings);
        let posting_len = u64::try_from(encoded.len()).expect("posting list size fits u64");
        let doc_freq = u32::try_from(postings.len()).expect("posting list length fits u32");
        self.postings.extend_from_slice(&encoded);
        self.blocks.extend_from_slice(index.blocks());
        self.entries.push(WriterTerm {
            term: term.to_owned(),
            posting_offset,
            posting_len,
            doc_freq,
        });
        self.last_term = Some(term.to_owned());
    }

    /// Writes the data file and the manifest, returning a summary.
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Io`] when a file cannot be written and
    /// [`SegmentError::Corrupt`] if the accumulated sections overflow the
    /// footer's 64-bit offsets.
    ///
    /// # Panics
    ///
    /// Panics only if one term, the posting list length, or the term count
    /// exceeds `u32::MAX`, which cannot happen for a segment that fits in
    /// memory.
    pub fn finish(self) -> Result<SegmentSummary, SegmentError> {
        let mut dictionary = Vec::new();
        for entry in &self.entries {
            let term_len = u32::try_from(entry.term.len()).expect("term length fits u32");
            dictionary.extend_from_slice(&term_len.to_le_bytes());
            dictionary.extend_from_slice(entry.term.as_bytes());
            dictionary.extend_from_slice(&entry.posting_offset.to_le_bytes());
            dictionary.extend_from_slice(&entry.posting_len.to_le_bytes());
            dictionary.extend_from_slice(&entry.doc_freq.to_le_bytes());
        }

        let mut block_meta = Vec::with_capacity(self.blocks.len() * BLOCK_META_SIZE);
        for block in &self.blocks {
            block_meta.extend_from_slice(&block.first_doc_id.to_le_bytes());
            block_meta.extend_from_slice(
                &u64::try_from(block.byte_offset)
                    .expect("block offset fits u64")
                    .to_le_bytes(),
            );
            block_meta.extend_from_slice(&block.max_score.to_bits().to_le_bytes());
        }

        let dictionary_offset = u64::try_from(HEADER_SIZE).expect("header size fits u64");
        let dictionary_len = u64::try_from(dictionary.len()).expect("dictionary size fits u64");
        let postings_offset = dictionary_offset + dictionary_len;
        let postings_len = u64::try_from(self.postings.len()).expect("postings size fits u64");
        let block_meta_offset = postings_offset + postings_len;
        let block_meta_len = u64::try_from(block_meta.len()).expect("block meta size fits u64");
        let footer_offset = block_meta_offset
            .checked_add(block_meta_len)
            .ok_or(SegmentError::Corrupt("segment exceeds 64-bit offsets"))?;
        let term_count = u32::try_from(self.entries.len()).expect("term count fits u32");

        let capacity = usize::try_from(footer_offset)
            .expect("segment offsets fit usize")
            .checked_add(FOOTER_SIZE)
            .ok_or(SegmentError::Corrupt("segment exceeds usize"))?;
        let mut file = Vec::with_capacity(capacity);
        file.extend_from_slice(&SEGMENT_MAGIC);
        file.extend_from_slice(&self.meta.format_version.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&self.meta.doc_count.to_le_bytes());
        file.extend_from_slice(&dictionary);
        file.extend_from_slice(&self.postings);
        file.extend_from_slice(&block_meta);
        debug_assert_eq!(
            u64::try_from(file.len()).expect("file length fits u64"),
            footer_offset
        );

        let checksum = crc32(&file);
        file.extend_from_slice(&FOOTER_MAGIC);
        file.extend_from_slice(&dictionary_offset.to_le_bytes());
        file.extend_from_slice(&dictionary_len.to_le_bytes());
        file.extend_from_slice(&postings_offset.to_le_bytes());
        file.extend_from_slice(&postings_len.to_le_bytes());
        file.extend_from_slice(&block_meta_offset.to_le_bytes());
        file.extend_from_slice(&block_meta_len.to_le_bytes());
        file.extend_from_slice(&term_count.to_le_bytes());
        file.extend_from_slice(&checksum.to_le_bytes());

        let data_size = u64::try_from(file.len()).expect("file length fits u64");
        let block_count = u64::try_from(self.blocks.len()).expect("block count fits u64");
        let manifest = SegmentManifest {
            format_version: self.meta.format_version,
            flags: 0,
            doc_count: self.meta.doc_count,
            term_count,
            block_count,
            data_size,
            data_crc32: checksum,
            dictionary_size: dictionary_len,
            postings_size: postings_len,
            block_meta_size: block_meta_len,
        };

        fs::write(self.dir.join(SEGMENT_FILE), &file)?;
        fs::write(self.dir.join(MANIFEST_FILE), manifest.render())?;

        Ok(SegmentSummary {
            format_version: self.meta.format_version,
            doc_count: self.meta.doc_count,
            term_count,
            block_count,
            data_size,
            data_crc32: checksum,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{SegmentManifest, crc32};

    #[test]
    fn crc32_matches_ieee_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    #[test]
    fn manifest_roundtrips_through_text() {
        let manifest = SegmentManifest {
            format_version: 1,
            flags: 0,
            doc_count: 42,
            term_count: 7,
            block_count: 3,
            data_size: 4096,
            data_crc32: 0xDEAD_BEEF,
            dictionary_size: 128,
            postings_size: 512,
            block_meta_size: 48,
        };
        let text = manifest.render();
        assert_eq!(
            SegmentManifest::parse(&text).expect("parse manifest"),
            manifest
        );
        assert_eq!(text.lines().count(), 12);
    }

    #[test]
    fn manifest_parser_rejects_malformed_text() {
        let valid = SegmentManifest {
            format_version: 1,
            flags: 0,
            doc_count: 1,
            term_count: 1,
            block_count: 1,
            data_size: 100,
            data_crc32: 1,
            dictionary_size: 10,
            postings_size: 10,
            block_meta_size: 16,
        }
        .render();
        assert!(SegmentManifest::parse(&valid).is_ok());

        let missing = valid.replace("doc_count=1\n", "");
        assert!(SegmentManifest::parse(&missing).is_err());

        let duplicate = format!("{valid}flags=0\n");
        assert!(SegmentManifest::parse(&duplicate).is_err());

        let bad_number = valid.replace("doc_count=1", "doc_count=one");
        assert!(SegmentManifest::parse(&bad_number).is_err());

        let bad_crc = valid.replace("data_crc32=0x00000001", "data_crc32=1");
        assert!(SegmentManifest::parse(&bad_crc).is_err());

        let unknown_key = format!("{valid}extra=1\n");
        assert!(SegmentManifest::parse(&unknown_key).is_err());

        let bad_format = valid.replace(super::MANIFEST_FORMAT, "other");
        assert!(SegmentManifest::parse(&bad_format).is_err());
    }
}
