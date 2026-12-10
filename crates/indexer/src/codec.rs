//! Alternative posting-list codecs, measured against the default `VByte` codec.
//!
//! The segment format stores posting lists with the variable-byte codec of
//! [`browspriv_engine::postings`]. This module adds three alternatives so the compression
//! progression of PRD section 7.3 can be measured on real posting lists
//! without changing the on-disk format:
//!
//! - [`Codec::BitPacked`]: per 128-posting block, doc-id deltas and term
//!   frequencies are bit-packed separately, each at the width of its block
//!   maximum. A full block is the SIMD-BP128 layout: 128 values of `b` bits
//!   packed contiguously into `b` 128-bit words. For `b = 11`, eleven 128-bit
//!   words hold 128 values, and a value can straddle a 32-bit lane (the
//!   documented 11-bit lane groups); the implementation is scalar but writes
//!   exactly that bit layout.
//! - [`Codec::StreamVByte`]: a Stream VByte-style layout. A control byte per
//!   four integers stores each integer's byte length in two bits, and the data
//!   bytes are separated into lanes: the first byte of every integer in the
//!   group, then the second byte of every integer that has one, and so on.
//! - [`Codec::EliasFano`]: Elias-Fano coding of the strictly increasing doc
//!   ids (the optional doc-id comparison of the PRD), with term frequencies
//!   stored as `VByte`.
//!
//! Every decoder is total: malformed input is rejected with a
//! [`DecodeError`], never a panic. All multi-byte values are little-endian.

use browspriv_engine::postings::{
    DecodeError, POSTINGS_PER_BLOCK, decode_postings, doc_delta, encode_postings, read_u32,
    read_u64, write_u32, write_u64,
};

/// A posting-list codec.
///
/// [`Codec::VByte`] is the segment format's default; the others exist for the
/// compression-progression measurement and are not part of the on-disk
/// format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// Variable-byte LEB128, the default of the segment format.
    VByte,
    /// Per-128-posting block bit packing (SIMD-BP128 layout for full blocks).
    BitPacked,
    /// Stream VByte-style control bytes with lane-separated data bytes.
    StreamVByte,
    /// Elias-Fano doc ids with `VByte` term frequencies.
    EliasFano,
}

impl Codec {
    /// Every codec, in the order the benchmark reports them.
    pub const ALL: [Self; 4] = [
        Self::VByte,
        Self::BitPacked,
        Self::StreamVByte,
        Self::EliasFano,
    ];

    /// Short stable name, used in the benchmark table and the CP6 log.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::VByte => "VByte",
            Self::BitPacked => "BitPacked",
            Self::StreamVByte => "StreamVByte",
            Self::EliasFano => "EliasFano",
        }
    }
}

/// Encodes `postings` with `codec`.
///
/// The input contract is the same for every codec: doc ids strictly
/// increasing.
///
/// # Panics
///
/// Same as [`encode_postings`]: panics if `postings` is not strictly
/// increasing by doc id, or if its first doc id is `u32::MAX` (the first
/// delta, `doc_id + 1`, would not fit a `u32`).
#[must_use]
pub fn encode(codec: Codec, postings: &[(u32, u32)]) -> Vec<u8> {
    match codec {
        Codec::VByte => encode_postings(postings),
        Codec::BitPacked => encode_bitpacked(postings),
        Codec::StreamVByte => encode_stream_vbyte(postings),
        Codec::EliasFano => encode_elias_fano(postings),
    }
}

/// Decodes `input` with `codec`.
///
/// # Errors
///
/// Returns a [`DecodeError`] for truncated input, zero doc-id deltas, doc ids
/// that overflow `u32`, and codec-specific structural corruption.
///
/// # Examples
///
/// ```
/// use browspriv_indexer::codec::{Codec, decode, encode};
///
/// let postings = vec![(1, 3), (7, 1), (42, 9)];
/// for codec in Codec::ALL {
///     let bytes = encode(codec, &postings);
///     assert_eq!(decode(codec, &bytes).expect("valid encoding"), postings);
/// }
/// ```
pub fn decode(codec: Codec, input: &[u8]) -> Result<Vec<(u32, u32)>, DecodeError> {
    match codec {
        Codec::VByte => decode_postings(input),
        Codec::BitPacked => decode_bitpacked(input),
        Codec::StreamVByte => decode_stream_vbyte(input),
        Codec::EliasFano => decode_elias_fano(input),
    }
}

/// Number of bits needed to represent `value` (`0` for `0`).
fn bits_needed(value: u32) -> u32 {
    value.bit_width()
}

/// Mask of the low `width` bits; `width` must be at most 32.
fn low_mask(width: u32) -> u32 {
    if width == 0 {
        0
    } else {
        u32::MAX >> (u32::BITS - width)
    }
}

/// Writes `value`'s low `width` bits at `bit_offset`, LSB-first.
fn write_bits(bytes: &mut [u8], bit_offset: usize, width: u32, value: u32) {
    let width = usize::try_from(width).expect("a bit width fits usize");
    let mut index = 0;
    while index < width {
        let bit = bit_offset + index;
        let shift = bit % 8;
        let take = (8 - shift).min(width - index);
        let chunk = (value >> index) & low_mask(u32::try_from(take).expect("take fits u32"));
        let chunk = u8::try_from(chunk << shift).expect("a chunk fits one byte");
        bytes[bit / 8] |= chunk;
        index += take;
    }
}

/// Reads `width` bits at `bit_offset`, LSB-first.
fn read_bits(bytes: &[u8], bit_offset: usize, width: u32) -> u32 {
    let width = usize::try_from(width).expect("a bit width fits usize");
    let mut value = 0u32;
    let mut index = 0;
    while index < width {
        let bit = bit_offset + index;
        let shift = bit % 8;
        let take = (8 - shift).min(width - index);
        let mask = (1u16 << take) - 1;
        let chunk = (u16::from(bytes[bit / 8]) >> shift) & mask;
        value |= u32::from(chunk) << index;
        index += take;
    }
    value
}

/// Appends `values` bit-packed at `width` bits each, LSB-first.
fn pack_bits(out: &mut Vec<u8>, values: &[u32], width: u32) {
    if width == 0 {
        return;
    }
    let width_usize = usize::try_from(width).expect("a bit width fits usize");
    let total_bits = values
        .len()
        .checked_mul(width_usize)
        .expect("bit buffer length fits usize");
    let start = out.len();
    out.resize(start + total_bits.div_ceil(8), 0);
    for (index, &value) in values.iter().enumerate() {
        write_bits(&mut out[start..], index * width_usize, width, value);
    }
}

/// Encodes a posting list with per-block bit packing.
///
/// Each block of at most [`POSTINGS_PER_BLOCK`] postings is a three-byte
/// header (posting count minus one, doc-delta bit width, tf bit width)
/// followed by the bit-packed doc-id deltas and the bit-packed term
/// frequencies. The last block may be short; a full block is exactly the
/// SIMD-BP128 layout (`width * 16` bytes per 128 values).
///
/// # Panics
///
/// Same as [`encode_postings`].
#[must_use]
pub fn encode_bitpacked(postings: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(postings.len() * 2);
    let mut previous = None;
    for block in postings.chunks(POSTINGS_PER_BLOCK) {
        let mut deltas = Vec::with_capacity(block.len());
        let mut tfs = Vec::with_capacity(block.len());
        for &(doc_id, tf) in block {
            deltas.push(doc_delta(previous, doc_id));
            previous = Some(doc_id);
            tfs.push(tf);
        }
        let doc_bits = deltas.iter().copied().map(bits_needed).max().unwrap_or(0);
        let tf_bits = tfs.iter().copied().map(bits_needed).max().unwrap_or(0);
        out.push(u8::try_from(block.len() - 1).expect("a block holds at most 128 postings"));
        out.push(u8::try_from(doc_bits).expect("a bit width fits u8"));
        out.push(u8::try_from(tf_bits).expect("a bit width fits u8"));
        pack_bits(&mut out, &deltas, doc_bits);
        pack_bits(&mut out, &tfs, tf_bits);
    }
    out
}

/// Decodes a bit-packed posting list.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] for a cut-off header or block,
/// [`DecodeError::Corrupt`] for a bit width above 32,
/// [`DecodeError::ZeroDelta`] for a zero doc-id delta and
/// [`DecodeError::DocIdOverflow`] when a delta pushes a doc id past
/// `u32::MAX`.
pub fn decode_bitpacked(mut input: &[u8]) -> Result<Vec<(u32, u32)>, DecodeError> {
    let mut postings = Vec::new();
    let mut previous: Option<u32> = None;
    while !input.is_empty() {
        let Some((&count_byte, rest)) = input.split_first() else {
            return Err(DecodeError::Truncated);
        };
        let Some((&doc_byte, rest)) = rest.split_first() else {
            return Err(DecodeError::Truncated);
        };
        let Some((&tf_byte, rest)) = rest.split_first() else {
            return Err(DecodeError::Truncated);
        };
        input = rest;
        let count = usize::from(count_byte) + 1;
        let doc_bits = u32::from(doc_byte);
        let tf_bits = u32::from(tf_byte);
        if doc_bits > 32 || tf_bits > 32 {
            return Err(DecodeError::Corrupt("bit-packed width above 32"));
        }
        let doc_width = usize::try_from(doc_bits)
            .map_err(|_| DecodeError::Corrupt("bit-packed width does not fit usize"))?;
        let tf_width = usize::try_from(tf_bits)
            .map_err(|_| DecodeError::Corrupt("bit-packed width does not fit usize"))?;
        let doc_bytes = (count * doc_width).div_ceil(8);
        let tf_bytes = (count * tf_width).div_ceil(8);
        let needed = doc_bytes
            .checked_add(tf_bytes)
            .ok_or(DecodeError::Truncated)?;
        if input.len() < needed {
            return Err(DecodeError::Truncated);
        }
        let (doc_data, rest) = input.split_at(doc_bytes);
        let (tf_data, rest) = rest.split_at(tf_bytes);
        input = rest;
        for index in 0..count {
            let delta = read_bits(doc_data, index * doc_width, doc_bits);
            let tf = read_bits(tf_data, index * tf_width, tf_bits);
            if delta == 0 {
                return Err(DecodeError::ZeroDelta);
            }
            let doc_id = match previous {
                None => delta - 1,
                Some(prev) => prev.checked_add(delta).ok_or(DecodeError::DocIdOverflow)?,
            };
            postings.push((doc_id, tf));
            previous = Some(doc_id);
        }
    }
    Ok(postings)
}

/// Number of bytes `value` needs in the Stream `VByte` data section (1 to 4).
fn byte_length(value: u32) -> u8 {
    let significant = value.bit_width();
    u8::try_from(significant.div_ceil(8).max(1)).expect("a u32 takes at most four bytes")
}

/// Byte `lane` of `value` (0 is the least significant).
fn byte_at(value: u32, lane: usize) -> u8 {
    u8::try_from((value >> (8 * lane)) & 0xFF).expect("a byte fits u8")
}

/// Encodes `values` in the Stream VByte-style layout.
///
/// A control byte per four integers stores each integer's byte length minus
/// one in two bits. The data bytes follow separated into lanes: for byte
/// position 0, the low byte of every integer in the group; then byte position
/// 1 of every integer that has one; and so on. The final group is padded with
/// zero values, which always take one byte.
#[must_use]
pub fn stream_vbyte_encode(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() + values.len().div_ceil(4));
    for group in values.chunks(4) {
        // The final group is padded with zero values so every control byte
        // describes exactly four integers.
        let mut padded = [0u32; 4];
        for (index, &value) in group.iter().enumerate() {
            padded[index] = value;
        }
        let mut control = 0u8;
        let mut lengths = [0u8; 4];
        for (index, &value) in padded.iter().enumerate() {
            let length = byte_length(value);
            lengths[index] = length;
            control |= (length - 1) << (2 * index);
        }
        out.push(control);
        for lane in 0..4 {
            for (index, &value) in padded.iter().enumerate() {
                if usize::from(lengths[index]) > lane {
                    out.push(byte_at(value, lane));
                }
            }
        }
    }
    out
}

/// Decodes the Stream VByte-style layout.
///
/// The final group is decoded in full, so a padded encoder yields up to three
/// trailing zero values; callers that need the exact count carry it
/// separately (see [`encode_stream_vbyte`]).
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] when a control byte promises more data
/// bytes than the input holds.
pub fn stream_vbyte_decode(mut input: &[u8]) -> Result<Vec<u32>, DecodeError> {
    let mut values = Vec::new();
    while !input.is_empty() {
        let Some((&control, rest)) = input.split_first() else {
            break;
        };
        input = rest;
        let mut lengths = [0usize; 4];
        for (index, length) in lengths.iter_mut().enumerate() {
            *length = usize::from((control >> (2 * index)) & 0b11) + 1;
        }
        let mut group = [0u32; 4];
        for lane in 0..4 {
            for (index, &length) in lengths.iter().enumerate() {
                if length > lane {
                    let Some((&byte, rest)) = input.split_first() else {
                        return Err(DecodeError::Truncated);
                    };
                    input = rest;
                    group[index] |= u32::from(byte) << (8 * lane);
                }
            }
        }
        values.extend_from_slice(&group);
    }
    Ok(values)
}

/// Encodes a posting list with the Stream VByte-style integer codec.
///
/// The interleaved `(doc delta, tf)` integer sequence is prefixed with its
/// length as a `VByte` varint, so the decoder can drop the zero padding of the
/// final group.
///
/// # Panics
///
/// Same as [`encode_postings`].
#[must_use]
pub fn encode_stream_vbyte(postings: &[(u32, u32)]) -> Vec<u8> {
    let mut values = Vec::with_capacity(postings.len() * 2);
    let mut previous = None;
    for &(doc_id, tf) in postings {
        values.push(doc_delta(previous, doc_id));
        previous = Some(doc_id);
        values.push(tf);
    }
    let mut out = Vec::new();
    write_u32(
        &mut out,
        u32::try_from(values.len()).expect("the integer count fits u32"),
    );
    out.extend_from_slice(&stream_vbyte_encode(&values));
    out
}

/// Decodes a Stream VByte-encoded posting list.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] for a cut-off count or data stream,
/// [`DecodeError::Corrupt`] for an odd integer count or non-zero padding,
/// [`DecodeError::ZeroDelta`] for a zero doc-id delta and
/// [`DecodeError::DocIdOverflow`] when a delta pushes a doc id past
/// `u32::MAX`.
pub fn decode_stream_vbyte(mut input: &[u8]) -> Result<Vec<(u32, u32)>, DecodeError> {
    let count = usize::try_from(read_u32(&mut input)?)
        .map_err(|_| DecodeError::Corrupt("integer count does not fit usize"))?;
    let values = stream_vbyte_decode(input)?;
    if values.len() < count {
        return Err(DecodeError::Truncated);
    }
    if count % 2 != 0 {
        return Err(DecodeError::Corrupt("odd integer count"));
    }
    if values[count..].iter().any(|&value| value != 0) {
        return Err(DecodeError::Corrupt(
            "non-zero padding after the last group",
        ));
    }
    let mut postings = Vec::with_capacity(count / 2);
    let mut previous: Option<u32> = None;
    let (pairs, _) = values[..count].as_chunks::<2>();
    for pair in pairs {
        let delta = pair[0];
        if delta == 0 {
            return Err(DecodeError::ZeroDelta);
        }
        let doc_id = match previous {
            None => delta - 1,
            Some(prev) => prev.checked_add(delta).ok_or(DecodeError::DocIdOverflow)?,
        };
        postings.push((doc_id, pair[1]));
        previous = Some(doc_id);
    }
    Ok(postings)
}

/// Encodes a strictly increasing doc-id sequence with Elias-Fano.
///
/// The sequence is shifted to the non-decreasing `y_i = id_i - i` with
/// universe `U = y_last + 1`. With `L = min(floor(log2(U / n)), 31)`, the low
/// `L` bits of every `y_i` are bit-packed and the high parts are stored as a
/// unary bitvector with a one at `h_i + i`. The output is `n` (varint), `L`
/// (one byte), `U` (varint `u64`), the packed lows, then the high bitvector.
///
/// # Panics
///
/// Panics if `ids` is not strictly increasing, or if its length does not fit
/// a `u32`.
#[must_use]
pub fn elias_fano_encode(ids: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = u32::try_from(ids.len()).expect("the doc count fits u32");
    write_u32(&mut out, n);
    if ids.is_empty() {
        return out;
    }
    assert!(
        ids.windows(2).all(|window| window[0] < window[1]),
        "doc ids must strictly increase"
    );
    let shifted: Vec<u32> = ids
        .iter()
        .enumerate()
        .map(|(index, &id)| {
            id.checked_sub(u32::try_from(index).expect("the doc count fits u32"))
                .expect("doc ids must strictly increase")
        })
        .collect();
    let last = *shifted.last().expect("the sequence is non-empty");
    let universe = u64::from(last) + 1;
    let count = u64::from(n);
    let ratio = universe / count;
    let width = if ratio == 0 {
        0
    } else {
        u64::BITS - 1 - ratio.leading_zeros()
    }
    .min(31);
    out.push(u8::try_from(width).expect("a bit width fits u8"));
    write_u64(&mut out, universe);
    let lows: Vec<u32> = shifted.iter().map(|&y| y & low_mask(width)).collect();
    pack_bits(&mut out, &lows, width);
    let high_bits =
        usize::try_from((universe >> width) + count).expect("the high bitvector length fits usize");
    let mut high = vec![0u8; high_bits.div_ceil(8)];
    for (index, &y) in shifted.iter().enumerate() {
        let position = usize::try_from(
            (u64::from(y) >> width) + u64::try_from(index).expect("the index fits u64"),
        )
        .expect("the high position fits usize");
        high[position / 8] |= 1u8 << (position % 8);
    }
    out.extend_from_slice(&high);
    out
}

/// Decodes an Elias-Fano doc-id sequence.
///
/// # Errors
///
/// Returns [`DecodeError::Truncated`] for a cut-off header, low bits or high
/// bitvector, [`DecodeError::Corrupt`] for a low-bit width above 31, a
/// universe above `2^32`, or a high bitvector with fewer ones than ids,
/// [`DecodeError::DocIdOverflow`] when a decoded id exceeds `u32::MAX`, and
/// [`DecodeError::ZeroDelta`] when the decoded ids are not strictly
/// increasing.
pub fn elias_fano_decode(mut input: &[u8]) -> Result<Vec<u32>, DecodeError> {
    let n = usize::try_from(read_u32(&mut input)?)
        .map_err(|_| DecodeError::Corrupt("Elias-Fano doc count does not fit usize"))?;
    if n == 0 {
        return Ok(Vec::new());
    }
    let Some((&width, rest)) = input.split_first() else {
        return Err(DecodeError::Truncated);
    };
    input = rest;
    let width = u32::from(width);
    if width > 31 {
        return Err(DecodeError::Corrupt("Elias-Fano low-bit width above 31"));
    }
    let universe = read_u64(&mut input)?;
    if universe > u64::from(u32::MAX) + 1 {
        return Err(DecodeError::Corrupt("Elias-Fano universe above 2^32"));
    }
    let width_usize = usize::try_from(width)
        .map_err(|_| DecodeError::Corrupt("Elias-Fano width does not fit usize"))?;
    let low_bits = n
        .checked_mul(width_usize)
        .ok_or(DecodeError::Corrupt("Elias-Fano low-bit count overflows"))?;
    let low_bytes = low_bits.div_ceil(8);
    let high_bits = usize::try_from(
        (universe >> width)
            .checked_add(
                u64::try_from(n).map_err(|_| DecodeError::Corrupt("Elias-Fano count fits u64"))?,
            )
            .ok_or(DecodeError::Corrupt("Elias-Fano high-bit count overflows"))?,
    )
    .map_err(|_| DecodeError::Corrupt("Elias-Fano high-bit count does not fit usize"))?;
    let high_bytes = high_bits.div_ceil(8);
    let needed = low_bytes
        .checked_add(high_bytes)
        .ok_or(DecodeError::Truncated)?;
    if input.len() < needed {
        return Err(DecodeError::Truncated);
    }
    let (low_data, rest) = input.split_at(low_bytes);
    let (high_data, _) = rest.split_at(high_bytes);
    let mut ids = Vec::with_capacity(n);
    let mut high = 0u64;
    let mut bit = 0usize;
    for index in 0..n {
        loop {
            if bit >= high_bits {
                return Err(DecodeError::Corrupt(
                    "Elias-Fano high bits end before the last doc id",
                ));
            }
            let byte = high_data
                .get(bit / 8)
                .copied()
                .ok_or(DecodeError::Truncated)?;
            let set = (byte >> (bit % 8)) & 1 == 1;
            bit += 1;
            if set {
                break;
            }
            high += 1;
        }
        let low = u64::from(read_bits(low_data, index * width_usize, width));
        let shifted = (high << width) | low;
        let id = shifted
            + u64::try_from(index)
                .map_err(|_| DecodeError::Corrupt("Elias-Fano index fits u64"))?;
        if id > u64::from(u32::MAX) {
            return Err(DecodeError::DocIdOverflow);
        }
        let id = u32::try_from(id)
            .map_err(|_| DecodeError::Corrupt("Elias-Fano id checked against u32::MAX"))?;
        if let Some(&previous) = ids.last()
            && id <= previous
        {
            return Err(DecodeError::ZeroDelta);
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Encodes a posting list as Elias-Fano doc ids plus `VByte` term frequencies.
///
/// The Elias-Fano stream is prefixed with its byte length (`VByte` varint) so
/// the decoder can split it from the frequency stream.
///
/// # Panics
///
/// Same as [`encode_postings`].
#[must_use]
pub fn encode_elias_fano(postings: &[(u32, u32)]) -> Vec<u8> {
    let ids: Vec<u32> = postings.iter().map(|&(doc_id, _)| doc_id).collect();
    let encoded = elias_fano_encode(&ids);
    let mut out = Vec::with_capacity(encoded.len() + postings.len());
    write_u32(
        &mut out,
        u32::try_from(encoded.len()).expect("the Elias-Fano length fits u32"),
    );
    out.extend_from_slice(&encoded);
    for &(_, tf) in postings {
        write_u32(&mut out, tf);
    }
    out
}

/// Decodes an Elias-Fano plus `VByte` posting list.
///
/// # Errors
///
/// Returns the errors of [`elias_fano_decode`], [`DecodeError::Truncated`]
/// for a cut-off length or frequency stream, and [`DecodeError::Corrupt`]
/// for trailing bytes after the last frequency.
pub fn decode_elias_fano(mut input: &[u8]) -> Result<Vec<(u32, u32)>, DecodeError> {
    let encoded_len = usize::try_from(read_u32(&mut input)?)
        .map_err(|_| DecodeError::Corrupt("Elias-Fano length does not fit usize"))?;
    if input.len() < encoded_len {
        return Err(DecodeError::Truncated);
    }
    let (encoded, mut frequencies) = input.split_at(encoded_len);
    let ids = elias_fano_decode(encoded)?;
    let mut postings = Vec::with_capacity(ids.len());
    for id in ids {
        let tf = read_u32(&mut frequencies)?;
        postings.push((id, tf));
    }
    if !frequencies.is_empty() {
        return Err(DecodeError::Corrupt(
            "trailing bytes after the last term frequency",
        ));
    }
    Ok(postings)
}

#[cfg(test)]
mod tests {
    use super::{
        Codec, bits_needed, decode, decode_bitpacked, decode_elias_fano, decode_stream_vbyte,
        elias_fano_decode, elias_fano_encode, encode, encode_bitpacked, encode_elias_fano,
        encode_stream_vbyte, low_mask, pack_bits, read_bits, stream_vbyte_decode,
        stream_vbyte_encode, write_bits,
    };
    use browspriv_engine::postings::{DecodeError, POSTINGS_PER_BLOCK, write_u32, write_u64};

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
            u32::try_from(self.0 >> 32).expect("the upper half fits u32")
        }

        fn next_usize(&mut self, bound: usize) -> usize {
            usize::try_from(self.next_u32()).expect("u32 fits usize") % bound
        }
    }

    /// Posting lists that exercise empty, tiny, block-boundary and large ids.
    fn samples() -> Vec<Vec<(u32, u32)>> {
        let mut lists = vec![
            Vec::new(),
            vec![(0, 1)],
            vec![(0, 0)],
            vec![(5, 3)],
            vec![(0, 1), (1, u32::MAX)],
            vec![(u32::MAX - 1, 1), (u32::MAX, 2)],
            vec![(u32::MAX - 1, u32::MAX)],
        ];
        for len in [1, 4, 127, 128, 129, 256, 300] {
            lists.push(
                (0..len)
                    .map(|index| {
                        let index = u32::try_from(index).expect("test length fits u32");
                        (index * 4 + 1, 1 + index % 7)
                    })
                    .collect(),
            );
        }
        lists
    }

    #[test]
    fn every_codec_roundtrips_every_sample() {
        for list in samples() {
            for codec in Codec::ALL {
                let bytes = encode(codec, &list);
                assert_eq!(
                    decode(codec, &bytes),
                    Ok(list.clone()),
                    "{} on {list:?}",
                    codec.name()
                );
            }
        }
    }

    #[test]
    fn truncated_input_is_a_prefix_or_an_error() {
        let list: Vec<(u32, u32)> = (0..300u32)
            .map(|index| (index * 2, 1 + index % 5))
            .collect();
        for codec in Codec::ALL {
            let bytes = encode(codec, &list);
            for cut in 0..bytes.len() {
                if let Ok(decoded) = decode(codec, &bytes[..cut]) {
                    assert_eq!(decoded, list[..decoded.len()], "{} cut {cut}", codec.name());
                }
            }
        }
    }

    #[test]
    fn zero_delta_errors_for_every_codec() {
        assert_eq!(decode(Codec::VByte, &[0, 1]), Err(DecodeError::ZeroDelta));

        // One posting, doc-delta width 1, tf width 0, delta bits all zero.
        assert_eq!(decode_bitpacked(&[0, 1, 0, 0]), Err(DecodeError::ZeroDelta));

        // Count 2, one control byte, values (0, 1).
        let mut stream = Vec::new();
        write_u32(&mut stream, 2);
        stream.extend_from_slice(&stream_vbyte_encode(&[0, 1]));
        assert_eq!(decode_stream_vbyte(&stream), Err(DecodeError::ZeroDelta));

        // n = 2, L = 1, U = 5; lows (1, 0) decode to ids (5, 5).
        let mut elias = Vec::new();
        write_u32(&mut elias, 2);
        elias.push(1);
        write_u64(&mut elias, 5);
        pack_bits(&mut elias, &[1, 0], 1);
        elias.push(0b1100);
        assert_eq!(elias_fano_decode(&elias), Err(DecodeError::ZeroDelta));
    }

    #[test]
    fn doc_id_overflow_errors_for_every_codec() {
        // First doc u32::MAX - 1 then a delta of 2.
        let mut vbyte = Vec::new();
        write_u32(&mut vbyte, u32::MAX);
        write_u32(&mut vbyte, 1);
        write_u32(&mut vbyte, 2);
        write_u32(&mut vbyte, 1);
        assert_eq!(
            decode(Codec::VByte, &vbyte),
            Err(DecodeError::DocIdOverflow)
        );

        // Two postings, 32-bit deltas: u32::MAX then 2.
        let mut packed = vec![1, 32, 0];
        pack_bits(&mut packed, &[u32::MAX, 2], 32);
        assert_eq!(decode_bitpacked(&packed), Err(DecodeError::DocIdOverflow));

        // Count 4, values (u32::MAX, 1, 2, 1).
        let mut stream = Vec::new();
        write_u32(&mut stream, 4);
        stream.extend_from_slice(&stream_vbyte_encode(&[u32::MAX, 1, 2, 1]));
        assert_eq!(
            decode_stream_vbyte(&stream),
            Err(DecodeError::DocIdOverflow)
        );

        // n = 2, L = 31, U = 2^32; the second id is u32::MAX + 1.
        let mut elias = Vec::new();
        write_u32(&mut elias, 2);
        elias.push(31);
        write_u64(&mut elias, 1 << 32);
        pack_bits(&mut elias, &[0, u32::MAX >> 1], 31);
        elias.push(0b101);
        assert_eq!(elias_fano_decode(&elias), Err(DecodeError::DocIdOverflow));
    }

    #[test]
    fn bit_helpers_roundtrip_every_width() {
        let mut rng = Lcg::new(0xC0DE_1234_5678_9ABC);
        for width in 0..=32 {
            let values: Vec<u32> = (0..64).map(|_| rng.next_u32() & low_mask(width)).collect();
            let mut bytes = Vec::new();
            pack_bits(&mut bytes, &values, width);
            for (index, &value) in values.iter().enumerate() {
                assert_eq!(
                    read_bits(&bytes, index * usize::try_from(width).expect("fits"), width),
                    value
                );
            }
            let mut single = vec![0u8; 8];
            write_bits(&mut single, 3, width, values[0]);
            assert_eq!(read_bits(&single, 3, width), values[0]);
        }
        assert_eq!(bits_needed(0), 0);
        assert_eq!(bits_needed(u32::MAX), 32);
    }

    #[test]
    fn bit_packed_full_block_is_the_simd_bp128_layout() {
        // 128 postings, every delta and tf 1: one bit each.
        let postings: Vec<(u32, u32)> = (0..128u32).map(|index| (index, 1)).collect();
        let bytes = encode_bitpacked(&postings);
        assert_eq!(
            bytes[0],
            u8::try_from(POSTINGS_PER_BLOCK).expect("128 fits u8") - 1
        );
        assert_eq!(bytes[1], 1);
        assert_eq!(bytes[2], 1);
        // Header plus 128 bits of deltas plus 128 bits of tfs.
        assert_eq!(bytes.len(), 3 + 16 + 16);
        assert_eq!(decode_bitpacked(&bytes), Ok(postings));

        // The 11-bit case spans 11 128-bit words: 176 bytes for 128 values.
        let values: Vec<u32> = (0..128u32).map(|index| index * 17 % 2048).collect();
        let mut packed = Vec::new();
        pack_bits(&mut packed, &values, 11);
        assert_eq!(packed.len(), 11 * 16);
        for (index, &value) in values.iter().enumerate() {
            assert_eq!(read_bits(&packed, index * 11, 11), value);
        }
    }

    #[test]
    fn bit_packed_widths_are_per_block() {
        let mut postings: Vec<(u32, u32)> = (0..256u32).map(|index| (index, 1)).collect();
        for posting in &mut postings[128..] {
            posting.0 *= 1_000;
        }
        let bytes = encode_bitpacked(&postings);
        assert_eq!(bytes[0], 127);
        assert_eq!(bytes[1], 1);
        let first_block = 3 + 16 + 16;
        assert_eq!(bytes[first_block], 127);
        assert!(bytes[first_block + 1] > 1);
        assert_eq!(decode_bitpacked(&bytes), Ok(postings));
    }

    #[test]
    fn stream_vbyte_uses_lane_separated_data() {
        let values = [1u32, 0x0102, 0, 0x0001_0203];
        let encoded = stream_vbyte_encode(&values);
        // Lengths (1, 2, 1, 3) -> control 0b1000_0100.
        assert_eq!(encoded, [0x84, 0x01, 0x02, 0x00, 0x03, 0x01, 0x02, 0x01]);
        assert_eq!(stream_vbyte_decode(&encoded), Ok(values.to_vec()));
    }

    #[test]
    fn stream_vbyte_padding_is_zero_and_dropped() {
        // Three values pad the last group with one zero.
        let postings = [(7u32, 2u32), (9, 3)];
        let bytes = encode_stream_vbyte(&postings);
        assert_eq!(decode_stream_vbyte(&bytes), Ok(postings.to_vec()));

        // A corrupted non-zero padding value is rejected.
        let mut corrupt = Vec::new();
        write_u32(&mut corrupt, 2);
        corrupt.extend_from_slice(&stream_vbyte_encode(&[1, 1, 0, 9]));
        assert_eq!(
            decode_stream_vbyte(&corrupt),
            Err(DecodeError::Corrupt(
                "non-zero padding after the last group"
            ))
        );
    }

    #[test]
    fn elias_fano_is_compact_for_dense_ids() {
        let ids: Vec<u32> = (0..1_000).collect();
        let bytes = elias_fano_encode(&ids);
        // All shifted values are zero: one bit of high part per id plus header.
        assert!(bytes.len() < 150, "{} bytes", bytes.len());
        assert_eq!(elias_fano_decode(&bytes), Ok(ids));
    }

    #[test]
    fn elias_fano_roundtrips_sparse_and_boundary_ids() {
        for ids in [
            vec![0],
            vec![u32::MAX],
            vec![u32::MAX - 1, u32::MAX],
            vec![0, 1, 2, 3],
            vec![0, 5, 6, 100, 1_000, 1_000_000, u32::MAX - 1, u32::MAX],
        ] {
            let bytes = elias_fano_encode(&ids);
            assert_eq!(elias_fano_decode(&bytes), Ok(ids.clone()), "{ids:?}");
        }
    }

    #[test]
    fn elias_fano_posting_list_keeps_frequencies() {
        let postings = [(0u32, 1u32), (10, 5), (11, 0), (u32::MAX - 1, 7)];
        let bytes = encode_elias_fano(&postings);
        assert_eq!(decode_elias_fano(&bytes), Ok(postings.to_vec()));
    }

    #[test]
    fn corrupt_headers_are_rejected() {
        // Bit-packed width above 32.
        assert_eq!(
            decode_bitpacked(&[0, 33, 0]),
            Err(DecodeError::Corrupt("bit-packed width above 32"))
        );
        // Elias-Fano low-bit width above 31.
        let mut elias = Vec::new();
        write_u32(&mut elias, 1);
        elias.push(32);
        assert_eq!(
            elias_fano_decode(&elias),
            Err(DecodeError::Corrupt("Elias-Fano low-bit width above 31"))
        );
        // Elias-Fano universe above 2^32.
        let mut elias = Vec::new();
        write_u32(&mut elias, 1);
        elias.push(0);
        write_u64(&mut elias, (1 << 32) + 1);
        assert_eq!(
            elias_fano_decode(&elias),
            Err(DecodeError::Corrupt("Elias-Fano universe above 2^32"))
        );
    }

    #[test]
    fn fuzz_each_codec_roundtrips_and_never_panics() {
        let mut rng = Lcg::new(0x5EED_0C0D_EC00_1234);
        for case in 0..2_000 {
            let len = rng.next_usize(40);
            let mut postings = Vec::with_capacity(len);
            let mut doc_id = rng.next_u32() % 1_000;
            for _ in 0..len {
                let tf = rng.next_u32() % 9;
                postings.push((doc_id, tf));
                doc_id = doc_id
                    .checked_add(1 + rng.next_u32() % 1_000)
                    .expect("fuzz doc ids stay well below u32::MAX");
            }
            for codec in Codec::ALL {
                let bytes = encode(codec, &postings);
                assert_eq!(
                    decode(codec, &bytes).expect("encoded list decodes"),
                    postings,
                    "{} case {case}",
                    codec.name()
                );
                // A random bit flip must never panic.
                if !bytes.is_empty() {
                    let mut corrupted = bytes.clone();
                    let position = rng.next_usize(corrupted.len());
                    let bit = rng.next_u32() % 8;
                    corrupted[position] ^= 1 << bit;
                    let _ = decode(codec, &corrupted);
                }
            }
        }
    }
}
