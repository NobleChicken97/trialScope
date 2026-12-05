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
//! Implemented so far: the posting-list codec v1 ([`postings`]), with
//! variable-byte integers, delta/tf pairs and 128-posting blocks.

pub mod postings;

pub use postings::{
    BlockIndex, BlockMeta, DecodeError, POSTINGS_PER_BLOCK, decode_postings, encode_blocks,
    encode_postings, read_u32, read_u64, write_u32, write_u64,
};
