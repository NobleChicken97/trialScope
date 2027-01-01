#![no_main]

//! Fuzz target for the pure posting-list decoders in
//! `browspriv_engine::postings`.
//!
//! The decoder contract (crates/engine/src/postings.rs) is totality: every
//! byte slice either decodes or is rejected with a `DecodeError`, never a
//! panic. The primary assertion is therefore "returns `Ok`/`Err`, never
//! panics" for each decoder.
//!
//! Where a decoder returns `Ok`, the result is re-encoded with the matching
//! encoder and decoded again, and the two values must be equal:
//!
//! - `decode_postings` <-> `encode_postings`
//! - `decode_postings_with_positions` <-> `encode_postings_with_positions`
//! - `decode_block(.., has_positions = false)` <-> `encode_postings`
//! - `decode_block_with_positions` <-> `encode_postings_with_positions`
//!
//! Re-encoding a decoded value cannot trip the encoders' preconditions
//! (strictly increasing doc ids / positions, first doc id below `u32::MAX`):
//! the decoders reject zero deltas, so doc ids and positions strictly
//! increase, and the first doc id is `first_delta - 1` (or the caller-known
//! block start), hence below `u32::MAX` unless the block start itself is
//! `u32::MAX`. That one case is guarded below by skipping the re-encode.
//! The comparison is on decoded values, not bytes, because the decoders
//! accept non-canonical (padded) varints that the encoders write minimally.
//!
//! `decode_block(.., has_positions = true)` discards positions, so it has no
//! faithful re-encode; it is called and its doc-id invariants are checked.
//! `decode_doc_ids` is cross-checked against `decode_postings` when both
//! succeed on the same bytes.
//!
//! For the block decoders the caller-known first doc id is derived from the
//! first four input bytes (little-endian, zero-padded), so the fuzzer
//! controls it without a separate input channel.

use libfuzzer_sys::fuzz_target;

use browspriv_engine::postings::{
    decode_block, decode_block_with_positions, decode_doc_ids, decode_postings,
    decode_postings_with_positions, encode_postings, encode_postings_with_positions,
};

fuzz_target!(|data: &[u8]| {
    let mut header = [0u8; 4];
    let take = data.len().min(header.len());
    header[..take].copy_from_slice(&data[..take]);
    let first_doc_id = u32::from_le_bytes(header);

    if let Ok(postings) = decode_postings(data) {
        let encoded = encode_postings(&postings);
        assert_eq!(
            decode_postings(&encoded).expect("re-encoded postings must decode"),
            postings,
            "decode(encode(x)) must round-trip for decode_postings"
        );
        if let Ok(doc_ids) = decode_doc_ids(data, false) {
            let expected: Vec<u32> = postings.iter().map(|&(doc_id, _)| doc_id).collect();
            assert_eq!(
                doc_ids, expected,
                "decode_doc_ids must agree with decode_postings"
            );
        }
    }

    if let Ok(postings) = decode_postings_with_positions(data) {
        let encoded = encode_postings_with_positions(&postings);
        assert_eq!(
            decode_postings_with_positions(&encoded)
                .expect("re-encoded position postings must decode"),
            postings,
            "decode(encode(x)) must round-trip for decode_postings_with_positions"
        );
    }

    if let Ok(postings) = decode_block(data, first_doc_id, false)
        && let Some(&(first, _)) = postings.first()
    {
        assert_eq!(
            first, first_doc_id,
            "decode_block must start at first_doc_id"
        );
        if first_doc_id != u32::MAX {
            let encoded = encode_postings(&postings);
            assert_eq!(
                decode_block(&encoded, first_doc_id, false).expect("re-encoded block must decode"),
                postings,
                "decode(encode(x)) must round-trip for decode_block"
            );
        }
    }

    if let Ok(postings) = decode_block(data, first_doc_id, true)
        && let Some(&(first, _)) = postings.first()
    {
        assert_eq!(
            first, first_doc_id,
            "decode_block must start at first_doc_id"
        );
        assert!(
            postings.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "decode_block doc ids must strictly increase"
        );
    }

    if let Ok(postings) = decode_block_with_positions(data, first_doc_id)
        && let Some(&(first, _)) = postings.first()
    {
        assert_eq!(
            first, first_doc_id,
            "decode_block_with_positions must start at first_doc_id"
        );
        if first_doc_id != u32::MAX {
            let encoded = encode_postings_with_positions(&postings);
            assert_eq!(
                decode_block_with_positions(&encoded, first_doc_id)
                    .expect("re-encoded position block must decode"),
                postings,
                "decode(encode(x)) must round-trip for decode_block_with_positions"
            );
        }
    }
});
