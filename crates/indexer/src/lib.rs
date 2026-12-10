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
//! Implemented so far: the posting-list codec v1 ([`postings`], re-exported
//! from `browspriv-engine`), the alternative compression-progression codecs
//! ([`codec`]), the immutable segment format v3 writer ([`segment`]), the
//! segment reader ([`segment_reader`], re-exported from `browspriv-engine`),
//! and the checkpoint-5 builder ([`builder`]), field extraction ([`fields`])
//! and attribute columns ([`attributes`]).
//!
//! The segment reader, the posting codec and the format definition moved to
//! `browspriv-engine` so the engine can implement a segment-backed scorer
//! without a dependency cycle. The builder and the streaming writer stay
//! here; the re-exports keep `browspriv_indexer::postings::...` and
//! `browspriv_indexer::segment_reader::...` paths source-compatible.

pub mod attributes;
pub mod builder;
pub mod codec;
pub mod fields;
pub mod segment;

pub use codec::{Codec, decode as decode_with_codec, encode as encode_with_codec};

// The posting codec and the segment reader moved to `browspriv-engine` so the
// engine can implement a segment-backed scorer without a dependency cycle.
// Re-exporting the modules keeps every `browspriv_indexer::postings::...` and
// `browspriv_indexer::segment_reader::...` path working unchanged.
pub use browspriv_engine::{postings, segment_reader};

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
