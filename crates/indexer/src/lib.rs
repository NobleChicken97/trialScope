//! External-memory segment builder for the browsPriv index.
//!
//! Responsibilities (PRD section 7.3):
//! - sort-based, resumable and deterministic construction under a
//!   configurable memory bound;
//! - posting-list compression (variable-byte, SIMD group varint or Stream
//!   `VByte`, SIMD bit-packing, optional Elias-Fano for document IDs);
//! - columnar attribute storage indexed by document ID for filtering and
//!   ranking;
//! - per-field document lengths and averages for BM25F;
//! - block layout with skip data and per-block max scores for Block-Max WAND;
//! - immutable segments with checksums and a versioned manifest.
//!
//! Implemented so far: the posting-list codec v1 ([`postings`]), the
//! alternative compression-progression codecs ([`codec`]), the immutable
//! segment format v1 ([`segment`], [`segment_reader`]), and the checkpoint-5
//! builder ([`builder`]), field extraction ([`fields`]) and attribute columns
//! ([`attributes`]).

pub mod attributes;
pub mod builder;
pub mod codec;
pub mod fields;
pub mod postings;
pub mod segment;
pub mod segment_reader;

pub use codec::{Codec, decode as decode_with_codec, encode as encode_with_codec};

pub use attributes::{
    AGE_ABSENT, ATTRIBUTES_FILE, ATTRIBUTES_FORMAT_VERSION, ATTRIBUTES_MAGIC,
    ATTRIBUTES_MANIFEST_FILE, AttributeRow, Attributes, AttributesBuilder, AttributesError,
    AttributesSummary, PHASE_1, PHASE_2, PHASE_3, PHASE_4, PHASE_EARLY_1, PHASE_NA, PHASE_NONE,
    SEX_ALL, SEX_FEMALE, SEX_MALE, SEX_UNKNOWN, STATUS_UNKNOWN, days_since_epoch,
};
pub use builder::{
    BuildError, BuildStats, FieldStats, IndexBuilder, IndexConfig, IndexSummary, SEGMENTS_DIR,
};
pub use fields::{FIELD_COUNT, Field, for_each_token};
pub use postings::{
    BlockIndex, BlockMeta, DecodeError, POSTINGS_PER_BLOCK, decode_postings,
    decode_postings_with_positions, encode_blocks, encode_blocks_with_lengths,
    encode_blocks_with_positions, encode_blocks_with_positions_and_lengths, encode_postings,
    encode_postings_with_positions, read_u32, read_u64, write_u32, write_u64,
};
pub use segment::{
    BLOCK_META_SIZE, FLAG_POSITIONS, FOOTER_SIZE, FORMAT_VERSION, HEADER_SIZE, MANIFEST_FILE,
    SEGMENT_FILE, SegmentError, SegmentManifest, SegmentMeta, SegmentSummary, SegmentWriter,
    TERM_FLAG_POSITIONS, crc32,
};
pub use segment_reader::{SegmentReader, TermEntry};
