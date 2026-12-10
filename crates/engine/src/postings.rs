//! Posting-list codec v1: variable-byte integers, delta/tf pairs and
//! 128-posting blocks.
//!
//! # Integer coding
//!
//! Unsigned integers use LEB128 variable-byte coding (see [`write_u32`],
//! [`read_u32`], [`write_u64`] and [`read_u64`]): seven payload bits per byte,
//! least-significant group first, with the high bit set on every byte except
//! the last. Decoding never panics on malformed input; it returns a
//! [`DecodeError`] instead.
//!
//! # Posting list format v1
//!
//! A posting list is a sequence of `(doc_id, tf)` pairs whose doc ids strictly
//! increase. Each pair is stored as two varints: a doc-id delta followed by the
//! term frequency `tf`.
//!
//! The first delta is `doc_id + 1`, i.e. a delta from the virtual doc id `-1`.
//! That keeps doc id `0` representable while making a zero delta always
//! invalid. Every later delta is the difference from the previous doc id and
//! must therefore be at least one. Decoding rejects zero deltas, doc ids that
//! overflow `u32`, over-long varints and truncated input.
//!
//! # Posting list format v2 (positions)
//!
//! A position-aware posting list stores one more varint per term occurrence:
//!
//! ```text
//! (doc-id delta, tf, position delta...) repeated tf times per posting
//! ```
//!
//! Each posting carries exactly `tf` positions, strictly increasing within the
//! document. The first position is stored absolutely (position `0` is valid);
//! every later position is stored as the difference from the previous one and
//! must therefore be at least one. Positions are token ordinals inside one
//! field, so `pos + 1` is the next token of the same field. Decoding rejects a
//! zero position delta, a position that overflows `u32`, and truncated input.
//!
//! # Block layout
//!
//! Postings are grouped into fixed blocks of [`POSTINGS_PER_BLOCK`] (128)
//! entries. [`BlockIndex`] records, per block, the first doc id, the byte
//! offset of the block's first byte in the encoded stream (the skip data a
//! Block-Max WAND iterator needs), and two raw statistics for the block's
//! impact bound: the largest term frequency and the smallest document length
//! ([`BlockMeta::max_tf`], [`BlockMeta::min_doc_len`]).
//!
//! The index stores raw statistics rather than a finished max score because a
//! max score depends on query-time parameters (`k1`, `b`, the IDF and the
//! average length); a reader turns them into a bound with the same BM25
//! formula the engine scores with. A block's bound is the formula evaluated at
//! its largest tf and *smallest* document length, which dominates every
//! posting in the block: the contribution grows with tf and shrinks as the
//! length normalization grows.

use std::fmt;

/// Number of postings in one block of the block layout.
pub const POSTINGS_PER_BLOCK: usize = 128;

/// Errors returned when decoding posting data.
///
/// Decoding is total: every byte slice either decodes or is rejected with one
/// of these variants, never a panic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The input ended in the middle of a varint or of a `(delta, tf)` pair.
    Truncated,
    /// A varint did not fit the integer type it is decoded into.
    VarintOverflow,
    /// A doc-id delta was zero; doc ids must strictly increase.
    ZeroDelta,
    /// Adding a delta to the previous doc id overflowed `u32`.
    DocIdOverflow,
    /// A position delta was zero; positions must strictly increase.
    ZeroPositionDelta,
    /// Adding a delta to the previous position overflowed `u32`.
    PositionOverflow,
    /// A structural field of a non-varint codec is invalid; the message says
    /// which one. Never produced by the `VByte` codec.
    Corrupt(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated varint or posting pair"),
            Self::VarintOverflow => f.write_str("varint does not fit the target integer type"),
            Self::ZeroDelta => f.write_str("doc-id delta is zero; doc ids must strictly increase"),
            Self::DocIdOverflow => f.write_str("doc id overflows u32 when adding its delta"),
            Self::ZeroPositionDelta => {
                f.write_str("position delta is zero; positions must strictly increase")
            }
            Self::PositionOverflow => f.write_str("position overflows u32 when adding its delta"),
            Self::Corrupt(reason) => {
                f.write_str("corrupt compressed block: ")?;
                f.write_str(reason)
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// Appends `value` to `out` as an unsigned LEB128 varint.
pub fn write_u32(out: &mut Vec<u8>, value: u32) {
    write_u64(out, u64::from(value));
}

/// Appends `value` to `out` as an unsigned LEB128 varint.
pub fn write_u64(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        // The low byte carries the next seven-bit group; masking keeps the
        // payload and avoids a truncating cast.
        let payload = (value & 0x7F).to_le_bytes()[0];
        out.push(payload | 0x80);
        value >>= 7;
    }
    out.push(value.to_le_bytes()[0]);
}

/// Reads one unsigned LEB128 varint from the front of `input`, advancing it.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] if `input` ends mid-varint and
/// [`DecodeError::VarintOverflow`] if the value does not fit a `u32`.
pub fn read_u32(input: &mut &[u8]) -> Result<u32, DecodeError> {
    let value = read_varint(input, 5)?;
    u32::try_from(value).map_err(|_| DecodeError::VarintOverflow)
}

/// Reads one unsigned LEB128 varint from the front of `input`, advancing it.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] if `input` ends mid-varint and
/// [`DecodeError::VarintOverflow`] if the value does not fit a `u64`.
pub fn read_u64(input: &mut &[u8]) -> Result<u64, DecodeError> {
    read_varint(input, 10)
}

/// Reads a varint of at most `max_bytes` bytes into a `u64`.
fn read_varint(input: &mut &[u8], max_bytes: u32) -> Result<u64, DecodeError> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for _ in 0..max_bytes {
        let Some((&byte, rest)) = input.split_first() else {
            return Err(DecodeError::Truncated);
        };
        *input = rest;
        let payload = u64::from(byte & 0x7F);
        let Some(shifted) = payload.checked_shl(shift) else {
            return Err(DecodeError::VarintOverflow);
        };
        // `checked_shl` only rejects shifts past the width; this also rejects
        // payload bits that the shift would silently drop.
        if shifted >> shift != payload {
            return Err(DecodeError::VarintOverflow);
        }
        value |= shifted;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
    }
    Err(DecodeError::VarintOverflow)
}

/// Encodes a posting list in format v1.
///
/// `postings` must be strictly increasing by doc id. The output is a sequence
/// of `(doc-id delta, tf)` varint pairs; the [module docs](self) describe the
/// exact delta convention.
///
/// # Panics
///
/// Panics if `postings` is not strictly increasing by doc id, or if its first
/// doc id is `u32::MAX` (its `doc_id + 1` delta would not fit a `u32`).
#[must_use]
pub fn encode_postings(postings: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(postings.len() * 2);
    let mut previous = None;
    for &(doc_id, tf) in postings {
        push_pair(&mut out, previous, doc_id, tf);
        previous = Some(doc_id);
    }
    out
}

/// Decodes a posting list in format v1 into its `(doc_id, tf)` pairs.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] for a cut-off stream,
/// [`DecodeError::ZeroDelta`] when a doc-id delta is zero (doc ids are not
/// strictly increasing), [`DecodeError::DocIdOverflow`] when a delta pushes a
/// doc id past `u32::MAX`, and [`DecodeError::VarintOverflow`] for an over-long
/// varint.
///
/// # Examples
///
/// ```
/// use browspriv_engine::postings::{decode_postings, encode_postings};
///
/// let postings = vec![(2, 1), (5, 4), (9, 2)];
/// let bytes = encode_postings(&postings);
/// assert_eq!(decode_postings(&bytes).expect("valid stream"), postings);
/// assert!(decode_postings(&bytes[..bytes.len() - 1]).is_err());
/// ```
pub fn decode_postings(mut input: &[u8]) -> Result<Vec<(u32, u32)>, DecodeError> {
    let mut postings = Vec::new();
    let mut previous: Option<u32> = None;
    while !input.is_empty() {
        let delta = read_u32(&mut input)?;
        let tf = read_u32(&mut input)?;
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = match previous {
            // The first delta is `doc_id + 1`; it is non-zero, checked above.
            None => delta - 1,
            Some(prev) => prev.checked_add(delta).ok_or(DecodeError::DocIdOverflow)?,
        };
        postings.push((doc_id, tf));
        previous = Some(doc_id);
    }
    Ok(postings)
}

/// Decodes one posting block whose first document id is known.
///
/// A block is a byte range of a posting list that starts at a block boundary
/// (see [`BlockMeta`]): the first stored delta is the gap from the previous
/// block's last document, so the decoder takes the document id from
/// `first_doc_id` and ignores that first delta's value. That is what makes
/// blocks independently addressable: a Block-Max WAND cursor never decodes the
/// blocks before the one it needs.
///
/// `has_positions` selects the layout: position-aware blocks carry `tf`
/// position varints per posting, which are read and discarded here.
///
/// # Errors
///
/// Same rules as [`decode_postings`]: a truncated stream, a zero doc-id delta,
/// a doc id overflow or an over-long varint.
///
/// # Examples
///
/// ```
/// use browspriv_engine::postings::{decode_block, encode_postings};
///
/// let bytes = encode_postings(&[(2, 1), (5, 4)]);
/// // The first stored delta (3 = 2 + 1) names doc 2; the next delta (3)
/// // continues from there to doc 5.
/// assert_eq!(
///     decode_block(&bytes, 2, false).expect("valid block"),
///     vec![(2, 1), (5, 4)]
/// );
/// ```
pub fn decode_block(
    mut input: &[u8],
    first_doc_id: u32,
    has_positions: bool,
) -> Result<Vec<(u32, u32)>, DecodeError> {
    let mut postings = Vec::new();
    let mut previous: Option<u32> = Some(first_doc_id);
    let mut first = true;
    while !input.is_empty() {
        let delta = read_u32(&mut input)?;
        let tf = read_u32(&mut input)?;
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = if first {
            first_doc_id
        } else {
            previous
                .unwrap_or(first_doc_id)
                .checked_add(delta)
                .ok_or(DecodeError::DocIdOverflow)?
        };
        if has_positions {
            for _ in 0..tf {
                let _position = read_u32(&mut input)?;
            }
        }
        postings.push((doc_id, tf));
        previous = Some(doc_id);
        first = false;
        if postings.len() == POSTINGS_PER_BLOCK {
            break;
        }
    }
    Ok(postings)
}

/// Decodes one position-aware posting block whose first document id is known.
///
/// See [`decode_block`] for the block-addressing contract. Each posting's
/// positions are decoded exactly as [`decode_postings_with_positions`] does:
/// the first is absolute, every later one a strictly increasing delta.
///
/// # Errors
///
/// Same rules as [`decode_postings_with_positions`].
pub fn decode_block_with_positions(
    mut input: &[u8],
    first_doc_id: u32,
) -> Result<Vec<(u32, Vec<u32>)>, DecodeError> {
    let mut postings = Vec::new();
    let mut previous: Option<u32> = Some(first_doc_id);
    let mut first = true;
    while !input.is_empty() {
        let delta = read_u32(&mut input)?;
        let tf = read_u32(&mut input)?;
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = if first {
            first_doc_id
        } else {
            previous
                .unwrap_or(first_doc_id)
                .checked_add(delta)
                .ok_or(DecodeError::DocIdOverflow)?
        };
        let capacity = usize::try_from(tf).unwrap_or(usize::MAX).min(input.len());
        let mut positions = Vec::with_capacity(capacity);
        let mut previous_position: Option<u32> = None;
        for _ in 0..tf {
            let position_delta = read_u32(&mut input)?;
            let position = match previous_position {
                None => position_delta,
                Some(prev) => {
                    if position_delta == 0 {
                        return Err(DecodeError::ZeroPositionDelta);
                    }
                    prev.checked_add(position_delta)
                        .ok_or(DecodeError::PositionOverflow)?
                }
            };
            positions.push(position);
            previous_position = Some(position);
        }
        postings.push((doc_id, positions));
        previous = Some(doc_id);
        first = false;
        if postings.len() == POSTINGS_PER_BLOCK {
            break;
        }
    }
    Ok(postings)
}

/// Decodes only the document ids of a posting list.
///
/// Term frequencies are read (the layout needs them to know how many position
/// varints follow) and discarded; positions are skipped varint by varint. The
/// result is what the exact global-document-frequency scan needs, without
/// allocating a vector of positions per posting.
///
/// # Errors
///
/// Same rules as [`decode_postings`].
pub fn decode_doc_ids(mut input: &[u8], has_positions: bool) -> Result<Vec<u32>, DecodeError> {
    let mut doc_ids = Vec::new();
    let mut previous: Option<u32> = None;
    while !input.is_empty() {
        let delta = read_u32(&mut input)?;
        let tf = read_u32(&mut input)?;
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = match previous {
            None => delta - 1,
            Some(prev) => prev.checked_add(delta).ok_or(DecodeError::DocIdOverflow)?,
        };
        if has_positions {
            for _ in 0..tf {
                let _position = read_u32(&mut input)?;
            }
        }
        doc_ids.push(doc_id);
        previous = Some(doc_id);
    }
    Ok(doc_ids)
}

/// Encodes a position-aware posting list in format v2.
///
/// Each `(doc_id, positions)` pair is stored as a doc-id delta, the term
/// frequency (`positions.len()`), and the position delta sequence described in
/// the [module docs](self). `postings` must be strictly increasing by doc id
/// and every position list must be strictly increasing.
///
/// # Panics
///
/// Panics if the doc ids are not strictly increasing, if a position list is
/// not strictly increasing, if the first doc id is `u32::MAX`, or if a
/// position count or position does not fit a `u32`.
#[must_use]
pub fn encode_postings_with_positions(postings: &[(u32, Vec<u32>)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(postings.len() * 2);
    let mut previous = None;
    for (doc_id, positions) in postings {
        push_positions(&mut out, previous, *doc_id, positions);
        previous = Some(*doc_id);
    }
    out
}

/// Decodes a position-aware posting list in format v2.
///
/// The term frequency of each posting is the length of its position vector.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] for a cut-off stream,
/// [`DecodeError::ZeroDelta`] or [`DecodeError::DocIdOverflow`] for a bad
/// doc-id delta, [`DecodeError::ZeroPositionDelta`] or
/// [`DecodeError::PositionOverflow`] for a bad position delta, and
/// [`DecodeError::VarintOverflow`] for an over-long varint.
pub fn decode_postings_with_positions(
    mut input: &[u8],
) -> Result<Vec<(u32, Vec<u32>)>, DecodeError> {
    let mut postings = Vec::new();
    let mut previous_doc: Option<u32> = None;
    while !input.is_empty() {
        let delta = read_u32(&mut input)?;
        let tf = read_u32(&mut input)?;
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = match previous_doc {
            None => delta - 1,
            Some(prev) => prev.checked_add(delta).ok_or(DecodeError::DocIdOverflow)?,
        };
        // Every position takes at least one byte, so the remaining input
        // bounds the allocation a malformed `tf` can request.
        let capacity = usize::try_from(tf).unwrap_or(usize::MAX).min(input.len());
        let mut positions = Vec::with_capacity(capacity);
        let mut previous_position: Option<u32> = None;
        for _ in 0..tf {
            let position_delta = read_u32(&mut input)?;
            let position = match previous_position {
                None => position_delta,
                Some(prev) => {
                    if position_delta == 0 {
                        return Err(DecodeError::ZeroPositionDelta);
                    }
                    prev.checked_add(position_delta)
                        .ok_or(DecodeError::PositionOverflow)?
                }
            };
            positions.push(position);
            previous_position = Some(position);
        }
        postings.push((doc_id, positions));
        previous_doc = Some(doc_id);
    }
    Ok(postings)
}

/// Appends one `(delta, tf)` pair, enforcing the encoder's preconditions.
fn push_pair(out: &mut Vec<u8>, previous: Option<u32>, doc_id: u32, tf: u32) {
    write_u32(out, doc_delta(previous, doc_id));
    write_u32(out, tf);
}

/// Appends one `(doc-id delta, tf, position deltas)` posting.
fn push_positions(out: &mut Vec<u8>, previous: Option<u32>, doc_id: u32, positions: &[u32]) {
    write_u32(out, doc_delta(previous, doc_id));
    write_u32(
        out,
        u32::try_from(positions.len()).expect("position count must fit u32"),
    );
    let mut previous_position: Option<u32> = None;
    for &position in positions {
        match previous_position {
            None => write_u32(out, position),
            Some(prev) => {
                assert!(position > prev, "positions must strictly increase");
                write_u32(out, position - prev);
            }
        }
        previous_position = Some(position);
    }
}

/// Returns the doc-id delta for `doc_id`, enforcing the encoder's
/// preconditions.
///
/// The first posting stores `doc_id + 1` so a zero delta stays impossible;
/// later postings store the difference from `previous`, which must be
/// strictly smaller than `doc_id`. The alternative codecs in
/// `browspriv-indexer` share this rule.
///
/// # Panics
///
/// Panics when the first doc id is `u32::MAX`, or when `doc_id` is not
/// strictly greater than `previous`.
#[must_use]
pub fn doc_delta(previous: Option<u32>, doc_id: u32) -> u32 {
    match previous {
        None => doc_id
            .checked_add(1)
            .expect("first doc id must be below u32::MAX"),
        Some(prev) => {
            assert!(doc_id > prev, "doc ids must strictly increase");
            doc_id - prev
        }
    }
}

/// Metadata for one block of postings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockMeta {
    /// Doc id of the first posting in the block.
    pub first_doc_id: u32,
    /// Byte offset of the block's first byte in the encoded posting stream.
    pub byte_offset: usize,
    /// Largest term frequency of any posting in the block.
    pub max_tf: u32,
    /// Smallest document length of any posting in the block, or `0` when the
    /// encoder was not given document lengths.
    ///
    /// A consumer turning this into a block-max impact score must treat `0` as
    /// "unknown" and fall back to the term's own maximum: a posting's document
    /// length is at least its term frequency, so a real length is never zero.
    pub min_doc_len: u32,
}

/// Block index over a posting list: one [`BlockMeta`] per
/// [`POSTINGS_PER_BLOCK`] postings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockIndex {
    blocks: Vec<BlockMeta>,
}

impl BlockIndex {
    /// Number of blocks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Returns `true` when there are no blocks (the posting list is empty).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Builds an index from already decoded block metadata.
    ///
    /// The segment reader uses this to reconstruct a term's block index from
    /// the block metadata section stored on disk.
    #[must_use]
    pub fn from_blocks(blocks: Vec<BlockMeta>) -> Self {
        Self { blocks }
    }

    /// All block metadata, in posting order.
    #[must_use]
    pub fn blocks(&self) -> &[BlockMeta] {
        &self.blocks
    }

    /// Metadata of block `index`, if it exists.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&BlockMeta> {
        self.blocks.get(index)
    }

    /// Index of the block that would contain `doc_id`: the last block whose
    /// first doc id is at most `doc_id`.
    ///
    /// Returns `None` for an empty index or a doc id before the first posting.
    #[must_use]
    pub fn block_for_doc(&self, doc_id: u32) -> Option<usize> {
        self.blocks
            .partition_point(|block| block.first_doc_id <= doc_id)
            .checked_sub(1)
    }
}

/// Encodes a posting list and builds its [`BlockIndex`] in one pass.
///
/// The returned bytes are identical to the output of [`encode_postings`].
/// Document lengths are not recorded; use [`encode_blocks_with_lengths`] when
/// the block index should carry them.
///
/// # Panics
///
/// Same as [`encode_postings`]: panics on non-increasing doc ids or a first doc
/// id of `u32::MAX`.
#[must_use]
pub fn encode_blocks(postings: &[(u32, u32)]) -> (Vec<u8>, BlockIndex) {
    encode_blocks_with_lengths(postings, &[])
}

/// Encodes a posting list and builds its [`BlockIndex`] with document lengths.
///
/// `doc_lengths` is indexed by doc id (the length of the posting's document in
/// this field). A missing entry records [`BlockMeta::min_doc_len`] as `0`,
/// meaning unknown. The returned bytes are identical to the output of
/// [`encode_postings`].
///
/// # Panics
///
/// Same as [`encode_postings`]: panics on non-increasing doc ids or a first doc
/// id of `u32::MAX`.
#[must_use]
pub fn encode_blocks_with_lengths(
    postings: &[(u32, u32)],
    doc_lengths: &[u32],
) -> (Vec<u8>, BlockIndex) {
    encode_blocks_with(postings, doc_lengths, |out, previous, &(doc_id, tf)| {
        push_pair(out, previous, doc_id, tf);
        (doc_id, tf)
    })
}

/// Encodes a position-aware posting list and builds its [`BlockIndex`].
///
/// The returned bytes are identical to the output of
/// [`encode_postings_with_positions`]. Document lengths are not recorded; use
/// [`encode_blocks_with_positions_and_lengths`] when the block index should
/// carry them.
///
/// # Panics
///
/// Same as [`encode_postings_with_positions`]: panics on non-increasing doc
/// ids or positions, or a first doc id of `u32::MAX`.
#[must_use]
pub fn encode_blocks_with_positions(postings: &[(u32, Vec<u32>)]) -> (Vec<u8>, BlockIndex) {
    encode_blocks_with_positions_and_lengths(postings, &[])
}

/// Encodes a position-aware posting list and builds its [`BlockIndex`] with
/// document lengths.
///
/// See [`encode_blocks_with_lengths`] for the meaning of `doc_lengths`.
///
/// # Panics
///
/// Same as [`encode_postings_with_positions`]: panics on non-increasing doc
/// ids or positions, or a first doc id of `u32::MAX`.
#[must_use]
pub fn encode_blocks_with_positions_and_lengths(
    postings: &[(u32, Vec<u32>)],
    doc_lengths: &[u32],
) -> (Vec<u8>, BlockIndex) {
    encode_blocks_with(
        postings,
        doc_lengths,
        |out, previous, (doc_id, positions)| {
            push_positions(out, previous, *doc_id, positions);
            let tf = u32::try_from(positions.len()).expect("position count must fit u32");
            (*doc_id, tf)
        },
    )
}

/// Shared block-building loop: `encode` writes one item and returns its doc id
/// and term frequency.
fn encode_blocks_with<T>(
    items: &[T],
    doc_lengths: &[u32],
    mut encode: impl FnMut(&mut Vec<u8>, Option<u32>, &T) -> (u32, u32),
) -> (Vec<u8>, BlockIndex) {
    let mut out = Vec::with_capacity(items.len() * 2);
    let mut blocks = Vec::with_capacity(items.len().div_ceil(POSTINGS_PER_BLOCK));
    let mut previous = None;
    for (position, item) in items.iter().enumerate() {
        let block_start = position.is_multiple_of(POSTINGS_PER_BLOCK);
        let byte_offset = out.len();
        let (doc_id, tf) = encode(&mut out, previous, item);
        let doc_len = usize::try_from(doc_id)
            .ok()
            .and_then(|index| doc_lengths.get(index))
            .copied()
            .unwrap_or(0);
        if block_start {
            blocks.push(BlockMeta {
                first_doc_id: doc_id,
                byte_offset,
                max_tf: tf,
                min_doc_len: doc_len,
            });
        } else if let Some(block) = blocks.last_mut() {
            block.max_tf = block.max_tf.max(tf);
            // Zero means unknown; it never wins the minimum.
            if doc_len != 0 && (block.min_doc_len == 0 || doc_len < block.min_doc_len) {
                block.min_doc_len = doc_len;
            }
        }
        previous = Some(doc_id);
    }
    (out, BlockIndex { blocks })
}

#[cfg(test)]
mod tests {
    use super::{
        BlockIndex, POSTINGS_PER_BLOCK, decode_postings, decode_postings_with_positions,
        encode_blocks, encode_blocks_with_lengths, encode_blocks_with_positions,
        encode_blocks_with_positions_and_lengths, encode_postings, encode_postings_with_positions,
        read_u32, read_u64, write_u32, write_u64,
    };

    /// Deterministic pseudo-random generator (64-bit LCG, MMIX constants).
    struct Lcg(u64);

    impl Lcg {
        fn new(seed: u64) -> Self {
            Self(seed)
        }

        fn next_u32(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(self.0 >> 32).expect("upper half fits u32")
        }

        /// Uniform value in `0..bound`; `bound` must be non-zero.
        fn next_usize(&mut self, bound: usize) -> usize {
            usize::try_from(self.next_u32()).expect("u32 fits usize") % bound
        }
    }

    fn postings_of_len(len: usize) -> Vec<(u32, u32)> {
        (0..len)
            .map(|i| {
                let i = u32::try_from(i).expect("test length fits u32");
                (i * 2, 1 + i % 3)
            })
            .collect()
    }

    #[test]
    fn vbyte_roundtrips_boundary_values() {
        for value in [
            0,
            1,
            0x7F,
            0x80,
            0x81,
            0x3FFF,
            0x4000,
            u32::MAX / 2,
            u32::MAX - 1,
            u32::MAX,
        ] {
            let mut bytes = Vec::new();
            write_u32(&mut bytes, value);
            let mut input = bytes.as_slice();
            assert_eq!(read_u32(&mut input), Ok(value), "value {value:#x}");
            assert!(input.is_empty(), "value {value:#x} left trailing bytes");
        }

        for value in [
            0,
            1,
            0x7F,
            0x80,
            u64::from(u32::MAX),
            u64::from(u32::MAX) + 1,
            u64::MAX / 2,
            u64::MAX - 1,
            u64::MAX,
        ] {
            let mut bytes = Vec::new();
            write_u64(&mut bytes, value);
            let mut input = bytes.as_slice();
            assert_eq!(read_u64(&mut input), Ok(value), "value {value:#x}");
            assert!(input.is_empty(), "value {value:#x} left trailing bytes");
        }
    }

    #[test]
    fn vbyte_matches_known_leb128_encodings() {
        let mut bytes = Vec::new();
        write_u32(&mut bytes, 300);
        assert_eq!(bytes, [0xAC, 0x02]);

        let mut bytes = Vec::new();
        write_u32(&mut bytes, 624_485);
        assert_eq!(bytes, [0xE5, 0x8E, 0x26]);
    }

    #[test]
    fn vbyte_truncated_input_errors() {
        let mut bytes = Vec::new();
        write_u32(&mut bytes, u32::MAX);
        assert_eq!(bytes.len(), 5);
        for cut in 0..bytes.len() {
            let mut input = &bytes[..cut];
            assert_eq!(
                read_u32(&mut input),
                Err(super::DecodeError::Truncated),
                "cut {cut}"
            );
        }
    }

    #[test]
    fn vbyte_overflow_errors() {
        // Five bytes whose payload exceeds u32::MAX (0x1_0000_0000).
        let mut input: &[u8] = &[0xFF, 0xFF, 0xFF, 0xFF, 0x10];
        assert_eq!(
            read_u32(&mut input),
            Err(super::DecodeError::VarintOverflow)
        );

        // A continuation bit on the fifth byte is one byte too many for u32.
        let mut input: &[u8] = &[0xFF, 0xFF, 0xFF, 0xFF, 0x8F];
        assert_eq!(
            read_u32(&mut input),
            Err(super::DecodeError::VarintOverflow)
        );

        // u64: ten bytes whose last payload does not fit (0x2 << 63 is lost).
        let mut input: &[u8] = &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x02];
        assert_eq!(
            read_u64(&mut input),
            Err(super::DecodeError::VarintOverflow)
        );
    }

    #[test]
    fn empty_posting_list_roundtrips() {
        let bytes = encode_postings(&[]);
        assert_eq!(bytes, Vec::<u8>::new());
        assert_eq!(decode_postings(&bytes), Ok(Vec::new()));
    }

    #[test]
    fn single_posting_roundtrips() {
        for doc_id in [0, 1, 42, u32::MAX - 1] {
            let postings = [(doc_id, 1)];
            let bytes = encode_postings(&postings);
            assert_eq!(
                decode_postings(&bytes),
                Ok(postings.to_vec()),
                "doc {doc_id}"
            );
        }
    }

    #[test]
    fn many_postings_roundtrip() {
        let postings: Vec<(u32, u32)> = (0..10_000u32).map(|i| (i * 3, 1 + i % 5)).collect();
        let bytes = encode_postings(&postings);
        assert_eq!(decode_postings(&bytes), Ok(postings));
    }

    #[test]
    fn large_doc_ids_roundtrip() {
        let postings = [
            (u32::MAX - 10, 1),
            (u32::MAX - 5, 7),
            (u32::MAX - 1, 2),
            (u32::MAX, 9),
        ];
        let bytes = encode_postings(&postings);
        assert_eq!(decode_postings(&bytes), Ok(postings.to_vec()));
    }

    #[test]
    fn term_frequencies_above_one_roundtrip() {
        let postings = [(0, 2), (1, 128), (2, 300), (3, u32::MAX)];
        let bytes = encode_postings(&postings);
        assert_eq!(decode_postings(&bytes), Ok(postings.to_vec()));
    }

    #[test]
    fn truncated_posting_bytes_error_or_shorter_prefix() {
        let postings = [(0, 1), (7, 2), (1_000, 3)];
        let bytes = encode_postings(&postings);
        for cut in 0..bytes.len() {
            match decode_postings(&bytes[..cut]) {
                Ok(decoded) => {
                    assert_eq!(decoded, postings[..decoded.len()], "cut {cut}");
                }
                Err(super::DecodeError::Truncated) => {}
                Err(other) => panic!("unexpected error at cut {cut}: {other}"),
            }
        }
    }

    #[test]
    fn dangling_delta_errors() {
        let mut bytes = encode_postings(&[(1, 1)]);
        write_u32(&mut bytes, 5); // A delta without its tf.
        assert_eq!(decode_postings(&bytes), Err(super::DecodeError::Truncated));
    }

    #[test]
    fn zero_delta_errors() {
        // A zero first delta would mean doc id -1.
        let mut bytes = Vec::new();
        write_u32(&mut bytes, 0);
        write_u32(&mut bytes, 1);
        assert_eq!(decode_postings(&bytes), Err(super::DecodeError::ZeroDelta));

        // A zero delta after a valid posting would repeat the doc id.
        let mut bytes = encode_postings(&[(5, 1)]);
        write_u32(&mut bytes, 0);
        write_u32(&mut bytes, 1);
        assert_eq!(decode_postings(&bytes), Err(super::DecodeError::ZeroDelta));
    }

    #[test]
    fn doc_id_overflow_errors() {
        let mut bytes = Vec::new();
        write_u32(&mut bytes, u32::MAX); // First doc id: u32::MAX - 1.
        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 2); // One past u32::MAX.
        write_u32(&mut bytes, 1);
        assert_eq!(
            decode_postings(&bytes),
            Err(super::DecodeError::DocIdOverflow)
        );
    }

    #[test]
    fn position_lists_roundtrip() {
        let postings = vec![
            (0u32, vec![0u32]),
            (1, vec![0, 1, 2]),
            (7, vec![5, 9, 100, u32::MAX - 1]),
            (10, vec![]),
        ];
        let bytes = encode_postings_with_positions(&postings);
        assert_eq!(decode_postings_with_positions(&bytes), Ok(postings));
    }

    #[test]
    fn position_encoding_is_delta_coded() {
        // doc 0 -> delta 1; tf 2; first position 3; then 10 - 3 = 7.
        let bytes = encode_postings_with_positions(&[(0, vec![3, 10])]);
        assert_eq!(bytes, [1, 2, 3, 7]);
    }

    #[test]
    fn zero_position_delta_errors() {
        // doc 0, tf 2, positions 3 then a zero delta.
        let mut bytes = Vec::new();
        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 2);
        write_u32(&mut bytes, 3);
        write_u32(&mut bytes, 0);
        assert_eq!(
            decode_postings_with_positions(&bytes),
            Err(super::DecodeError::ZeroPositionDelta)
        );
    }

    #[test]
    fn position_overflow_errors() {
        let mut bytes = Vec::new();
        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 2);
        write_u32(&mut bytes, u32::MAX);
        write_u32(&mut bytes, 1);
        assert_eq!(
            decode_postings_with_positions(&bytes),
            Err(super::DecodeError::PositionOverflow)
        );
    }

    #[test]
    fn truncated_position_stream_errors_or_shorter_prefix() {
        let postings = vec![(0, vec![0, 2, 5]), (3, vec![1])];
        let bytes = encode_postings_with_positions(&postings);
        for cut in 0..bytes.len() {
            match decode_postings_with_positions(&bytes[..cut]) {
                Ok(decoded) => {
                    assert_eq!(decoded, postings[..decoded.len()], "cut {cut}");
                }
                Err(super::DecodeError::Truncated) => {}
                Err(other) => panic!("unexpected error at cut {cut}: {other}"),
            }
        }
    }

    #[test]
    fn position_block_index_groups_by_128() {
        let postings: Vec<(u32, Vec<u32>)> =
            (0..300u32).map(|index| (index, vec![index])).collect();
        let (bytes, index) = encode_blocks_with_positions(&postings);
        assert_eq!(bytes, encode_postings_with_positions(&postings));
        assert_eq!(index.len(), 3);
        assert_eq!(index.blocks()[0].first_doc_id, 0);
        assert_eq!(index.blocks()[1].first_doc_id, 128);
        assert_eq!(index.blocks()[2].first_doc_id, 256);
        assert_eq!(
            index.blocks()[1].byte_offset,
            encode_postings_with_positions(&postings[..128]).len()
        );
    }

    #[test]
    fn block_index_groups_postings_by_128() {
        for (len, expected_blocks) in [
            (0, 0),
            (1, 1),
            (127, 1),
            (128, 1),
            (129, 2),
            (256, 2),
            (257, 3),
        ] {
            let postings = postings_of_len(len);
            let (bytes, index) = encode_blocks(&postings);
            assert_eq!(bytes, encode_postings(&postings), "len {len}");
            assert_eq!(index.len(), expected_blocks, "len {len}");
            assert_eq!(index.is_empty(), expected_blocks == 0, "len {len}");
        }
    }

    #[test]
    fn block_entries_record_first_doc_and_offset() {
        let postings = postings_of_len(POSTINGS_PER_BLOCK * 2 + 5);
        let (bytes, index) = encode_blocks(&postings);
        assert_eq!(index.len(), 3);
        for (block, meta) in index.blocks().iter().enumerate() {
            let start = block * POSTINGS_PER_BLOCK;
            assert_eq!(meta.first_doc_id, postings[start].0, "block {block}");
            assert_eq!(
                meta.byte_offset,
                encode_postings(&postings[..start]).len(),
                "block {block}"
            );
            assert!(meta.byte_offset < bytes.len(), "block {block}");
            // Without lengths the minimum is unknown (zero), but the tf maximum
            // is still recorded.
            assert_eq!(
                meta.max_tf,
                postings[start..(start + POSTINGS_PER_BLOCK).min(postings.len())]
                    .iter()
                    .map(|&(_, tf)| tf)
                    .max()
                    .expect("a block is never empty"),
                "block {block}"
            );
            assert_eq!(meta.min_doc_len, 0, "block {block}");
        }
    }

    #[test]
    fn block_entries_record_tf_and_length_extremes() {
        // Doc ids with gaps, so lengths must be looked up by doc id, not by
        // posting position.
        let postings: Vec<(u32, u32)> = (0..300u32).map(|i| (i * 3, i % 11 + 1)).collect();
        let lengths: Vec<u32> = (0..900u32).map(|doc| 100 - doc % 50).collect();
        let (_, index) = encode_blocks_with_lengths(&postings, &lengths);
        assert_eq!(index.len(), postings.len().div_ceil(POSTINGS_PER_BLOCK));
        for (block, meta) in index.blocks().iter().enumerate() {
            let range =
                block * POSTINGS_PER_BLOCK..((block + 1) * POSTINGS_PER_BLOCK).min(postings.len());
            let expected_max_tf = range
                .clone()
                .map(|i| postings[i].1)
                .max()
                .expect("a block is never empty");
            let expected_min_doc_len = range
                .map(|i| lengths[usize::try_from(postings[i].0).expect("doc id fits usize")])
                .min()
                .expect("a block is never empty");
            assert_eq!(meta.max_tf, expected_max_tf, "block {block}");
            assert_eq!(meta.min_doc_len, expected_min_doc_len, "block {block}");
        }

        // The position-aware encoder records the same statistics, with tf
        // taken from the position count (byte offsets differ: positions add
        // bytes).
        let with_positions: Vec<(u32, Vec<u32>)> = postings
            .iter()
            .map(|&(doc, tf)| (doc, (0..tf).collect()))
            .collect();
        let (_, position_index) =
            encode_blocks_with_positions_and_lengths(&with_positions, &lengths);
        assert_eq!(position_index.len(), index.len());
        for (frequency, positioned) in index.blocks().iter().zip(position_index.blocks()) {
            assert_eq!(frequency.first_doc_id, positioned.first_doc_id);
            assert_eq!(frequency.max_tf, positioned.max_tf);
            assert_eq!(frequency.min_doc_len, positioned.min_doc_len);
        }
    }

    #[test]
    fn block_for_doc_maps_to_containing_block() {
        let postings = postings_of_len(POSTINGS_PER_BLOCK + 10);
        let (_, index) = encode_blocks(&postings);
        assert_eq!(index.block_for_doc(0), Some(0));
        assert_eq!(index.block_for_doc(postings[127].0), Some(0));
        assert_eq!(index.block_for_doc(postings[128].0), Some(1));
        assert_eq!(index.block_for_doc(u32::MAX), Some(1));

        let (_, empty) = encode_blocks(&[]);
        assert_eq!(empty.block_for_doc(0), None);

        let (_, index) = encode_blocks(&[(10, 1), (20, 1)]);
        assert_eq!(index.block_for_doc(9), None);
        assert_eq!(index.block_for_doc(10), Some(0));
        assert_eq!(index.get(0).map(|meta| meta.first_doc_id), Some(10));
        assert_eq!(index.get(1), None);
        assert_eq!(BlockIndex::default().len(), 0);
    }

    #[test]
    fn fuzz_encode_decode_roundtrip_and_no_panic() {
        let mut rng = Lcg::new(0x5EED_1234_ABCD_9876);
        for case in 0..10_000 {
            // A strictly increasing posting list with random gaps and tfs.
            let len = rng.next_usize(40);
            let mut postings = Vec::with_capacity(len);
            let mut doc_id = rng.next_u32() % 1_000;
            for _ in 0..len {
                let tf = 1 + rng.next_u32() % 7;
                postings.push((doc_id, tf));
                doc_id = doc_id
                    .checked_add(1 + rng.next_u32() % 1_000)
                    .expect("fuzz doc ids stay well below u32::MAX");
            }

            let bytes = encode_postings(&postings);
            assert_eq!(
                decode_postings(&bytes).expect("encoded list decodes"),
                postings,
                "case {case}"
            );

            // A random truncation must never panic: it is either a valid
            // prefix or a clean error.
            let cut = rng.next_usize(bytes.len() + 1);
            if let Ok(decoded) = decode_postings(&bytes[..cut]) {
                assert!(decoded.len() <= postings.len(), "case {case} cut {cut}");
                assert_eq!(decoded, postings[..decoded.len()], "case {case} cut {cut}");
            }

            // A random bit flip must never panic either.
            if !bytes.is_empty() {
                let mut corrupted = bytes.clone();
                let position = rng.next_usize(corrupted.len());
                let bit = rng.next_u32() % 8;
                corrupted[position] ^= 1 << bit;
                let _ = decode_postings(&corrupted);
            }

            // Position-aware lists round-trip too, including empty lists.
            let len = rng.next_usize(30);
            let mut with_positions: Vec<(u32, Vec<u32>)> = Vec::with_capacity(len);
            let mut doc = rng.next_u32() % 500;
            for _ in 0..len {
                let tf = rng.next_usize(6);
                let mut positions = Vec::with_capacity(tf);
                let mut position = rng.next_usize(20);
                for _ in 0..tf {
                    positions.push(u32::try_from(position).expect("fuzz positions stay small"));
                    position += 1 + rng.next_usize(10);
                }
                with_positions.push((doc, positions));
                doc = doc
                    .checked_add(1 + rng.next_u32() % 100)
                    .expect("fuzz doc ids stay well below u32::MAX");
            }
            let position_bytes = encode_postings_with_positions(&with_positions);
            assert_eq!(
                decode_postings_with_positions(&position_bytes).expect("encoded positions decode"),
                with_positions,
                "case {case}"
            );

            // Varint round-trip alongside, over the full u64 range.
            let value = (u64::from(rng.next_u32()) << 32) | u64::from(rng.next_u32());
            let mut varint = Vec::new();
            write_u64(&mut varint, value);
            let mut input = varint.as_slice();
            assert_eq!(read_u64(&mut input), Ok(value), "case {case}");
            assert!(input.is_empty(), "case {case}");
        }
    }
}
