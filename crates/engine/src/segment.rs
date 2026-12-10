//! Immutable segment format v3: layout, validation, checksum and manifest.
//!
//! A segment is one directory containing [`SEGMENT_FILE`] (the immutable data
//! file) and [`MANIFEST_FILE`] (deterministic metadata). The data file is a
//! sequence of little-endian sections:
//!
//! ```text
//! [header]      16 bytes
//!   0  magic "BPVS" (4 bytes)
//!   4  format version u32 (3)
//!   8  flags u32 (bit 0: at least one term carries positions)
//!  12  document count u32
//! [dictionary]  one entry per term, sorted by term bytes:
//!   term length u32, term bytes (UTF-8),
//!   posting offset u64, posting length u64, document frequency u32,
//!   term flags u8 (bit 0: this posting list carries positions)
//!   (the posting offset is relative to the start of the postings section)
//! [postings]    one encoded posting list per dictionary entry, in dictionary
//!               order (format v2, see [`crate::postings`]): `(doc delta, tf)`
//!               pairs, or `(doc delta, tf, position deltas)` when the term's
//!               flags announce positions
//! [block meta]  one entry per 128-posting block, in dictionary and posting
//!               order: first doc id u32, byte offset u64 (relative to the
//!               term's posting list), max tf u32, min doc length u32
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
//! Version 2 added the header flags bit, the per-term flags byte and the
//! optional position deltas of the posting codec. Version 3 replaced the
//! reserved max-score `f32` of each block entry with the raw `max tf` and
//! `min doc length` a reader turns into a Block-Max WAND bound. A v3 reader
//! also accepts v2 files (their block entries carry no statistics); it refuses
//! v1 and any other version with [`SegmentError::UnsupportedVersion`].
//!
//! The checksum is CRC-32/IEEE (the reflected `0xEDB88320` polynomial used by
//! zlib and PNG) over the header and all three sections; the footer itself is
//! validated structurally instead. Writing the same terms in the same order
//! produces byte-identical files: there are no timestamps anywhere.
//!
//! This module owns the format definition and the read-side validation types.
//! The streaming writer lives in `browspriv-indexer` (`segment::SegmentWriter`)
//! because it is construction code, not serving code; it writes exactly this
//! layout.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

use crate::postings::DecodeError;

/// Magic bytes at the start of a segment data file.
pub const SEGMENT_MAGIC: [u8; 4] = *b"BPVS";

/// Magic bytes at the start of a segment footer.
pub const FOOTER_MAGIC: [u8; 4] = *b"BPVF";

/// The segment format version this build writes.
pub const FORMAT_VERSION: u32 = 3;

/// Oldest segment format version this build still reads.
///
/// Version 2 files predate the block statistics: their block entries carry a
/// reserved max-score slot that the reader reports as unknown statistics.
pub const OLDEST_READ_VERSION: u32 = 2;

/// Header flag: at least one term of the segment carries positions.
pub const FLAG_POSITIONS: u32 = 1;

/// Per-term dictionary flag: this term's posting list carries positions.
pub const TERM_FLAG_POSITIONS: u8 = 1;

/// Name of the segment data file inside a segment directory.
pub const SEGMENT_FILE: &str = "segment.bpvs";

/// Name of the manifest file inside a segment directory.
pub const MANIFEST_FILE: &str = "manifest.txt";

/// Size in bytes of the fixed segment header.
pub const HEADER_SIZE: usize = 16;

/// Size in bytes of the fixed segment footer.
pub const FOOTER_SIZE: usize = 60;

/// Size in bytes of one serialized block metadata entry.
///
/// Version 3 layout: first doc id `u32`, byte offset `u64`, max tf `u32`,
/// min doc length `u32`. Version 2 entries were 16 bytes (a max-score `f32`
/// instead of the last two fields).
pub const BLOCK_META_SIZE: usize = 20;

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
///
/// # Examples
///
/// ```
/// use browspriv_engine::crc32;
///
/// assert_eq!(crc32(b""), 0);
/// assert_eq!(crc32(b"123456789"), 0xCBF4_3926); // the standard check value
/// ```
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
    /// Header flags (bit 0: positions present).
    pub flags: u32,
    /// Whether any term of the segment carries token positions.
    pub positions: bool,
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
            positions,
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
             positions={}\n\
             doc_count={doc_count}\n\
             term_count={term_count}\n\
             block_count={block_count}\n\
             data_file={SEGMENT_FILE}\n\
             data_size={data_size}\n\
             data_crc32=0x{data_crc32:08x}\n\
             dictionary_size={dictionary_size}\n\
             postings_size={postings_size}\n\
             block_meta_size={block_meta_size}\n",
            u8::from(positions)
        )
    }

    /// Parses manifest text produced by [`SegmentManifest::render`].
    ///
    /// # Errors
    ///
    /// Returns [`SegmentError::Manifest`] for a missing, duplicated or
    /// malformed key.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_engine::SegmentManifest;
    ///
    /// let text = "format=browspriv-segment-manifest\n\
    ///             format_version=3\n\
    ///             flags=0\n\
    ///             positions=0\n\
    ///             doc_count=2\n\
    ///             term_count=1\n\
    ///             block_count=1\n\
    ///             data_file=segment.bpvs\n\
    ///             data_size=64\n\
    ///             data_crc32=0x00000000\n\
    ///             dictionary_size=8\n\
    ///             postings_size=16\n\
    ///             block_meta_size=20\n";
    /// let manifest = SegmentManifest::parse(text).expect("valid manifest");
    /// assert_eq!(manifest.doc_count, 2);
    /// assert_eq!(manifest.render(), text);
    /// ```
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
            positions: parse_u8_field(take_field(&mut fields, "positions")?)? != 0,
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

/// Parses a manifest `u8` value.
fn parse_u8_field(value: &str) -> Result<u8, SegmentError> {
    value
        .parse()
        .map_err(|_| SegmentError::Manifest("invalid u8 in manifest"))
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
            format_version: 2,
            flags: 1,
            positions: true,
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
        assert_eq!(text.lines().count(), 13);
    }

    #[test]
    fn manifest_parser_rejects_malformed_text() {
        let valid = SegmentManifest {
            format_version: 2,
            flags: 0,
            positions: false,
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

        let bad_positions = valid.replace("positions=0", "positions=maybe");
        assert!(SegmentManifest::parse(&bad_positions).is_err());

        let bad_crc = valid.replace("data_crc32=0x00000001", "data_crc32=1");
        assert!(SegmentManifest::parse(&bad_crc).is_err());

        let unknown_key = format!("{valid}extra=1\n");
        assert!(SegmentManifest::parse(&unknown_key).is_err());

        let bad_format = valid.replace(super::MANIFEST_FORMAT, "other");
        assert!(SegmentManifest::parse(&bad_format).is_err());
    }
}
