//! Shared BM25/BM25F scoring primitives.
//!
//! Every retrieval path — the exhaustive in-memory scorers ([`crate::bm25`],
//! [`crate::bm25f`]), the in-memory pruning retrievers
//! ([`crate::pruning`]) and the segment-backed Block-Max WAND
//! ([`crate::segment_index`], [`crate::bm25f_retriever`]) — evaluates the same
//! three formulas through this module. Keeping them here means a segment
//! cursor cannot drift from the reference scorer on the arithmetic that
//! decides served == evaluated parity.
//!
//! ```text
//! idf(t)            = ln(1 + (N - df + 0.5) / (df + 0.5))
//! length_norm(l)    = 1 - b + b * l / avgdl            (1.0 when avgdl == 0)
//! saturation(tf)    = tf * (k1 + 1) / (tf + k1 * norm)
//! contribution      = weight * idf * saturation
//! ```
//!
//! The block bound evaluates the same contribution at a block's *largest*
//! term frequency and *smallest* document length, which dominates every
//! posting of the block because the contribution grows with `tf` and shrinks
//! as the length normalization grows.

/// Lucene-style inverse document frequency.
///
/// `0.0` when the term occurs in no document or the collection is empty.
/// This is the form both the engine and the served path use
/// ([`crate::bm25`], [`crate::bm25f`]); it is non-negative for every
/// `df <= doc_count`.
#[must_use]
#[allow(clippy::cast_precision_loss)] // Document counts stay far below 2^24; f32 is the scoring type.
pub fn inverse_document_frequency(doc_count: u32, document_frequency: u32) -> f32 {
    if doc_count == 0 || document_frequency == 0 {
        return 0.0;
    }
    let n = doc_count as f32;
    let df = document_frequency as f32;
    (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
}

/// Length normalization of a document of `length` tokens in a field whose
/// average length is `average_length`.
///
/// A zero average (an empty field or an empty index) disables the
/// normalization, matching the engine's reference scorers.
#[must_use]
#[allow(clippy::cast_precision_loss)] // Token counts stay far below 2^24; f32 is the scoring type.
pub fn length_norm(b: f32, length: u32, average_length: f32) -> f32 {
    if average_length > 0.0 {
        1.0 - b + b * (length as f32 / average_length)
    } else {
        1.0
    }
}

/// The saturating term-frequency factor `tf * (k1 + 1) / (tf + k1 * norm)`.
#[must_use]
#[allow(clippy::cast_precision_loss)] // Term frequencies stay far below 2^24; f32 is the scoring type.
pub fn saturation(tf: u32, k1: f32, norm: f32) -> f32 {
    let tf = tf as f32;
    tf * (k1 + 1.0) / (tf + k1 * norm)
}

/// One posting's weighted contribution.
///
/// `weight` is the product of the query weight and the field weight; the
/// engine's reference scorers call this with the field weight only (their
/// query carries no per-term weight).
#[must_use]
#[allow(clippy::cast_precision_loss)] // Term frequencies and lengths stay far below 2^24.
pub fn contribution(
    weight: f32,
    idf: f32,
    tf: u32,
    k1: f32,
    b: f32,
    length: u32,
    avgdl: f32,
) -> f32 {
    weight * idf * saturation(tf, k1, length_norm(b, length, avgdl))
}

/// Upper bound on the contribution of every posting in a block.
///
/// `max_tf` and `min_doc_len` are the raw block statistics the segment format
/// stores ([`crate::postings::BlockMeta`]). A `min_doc_len` of `0` means
/// "unknown" (format version 2 or no lengths recorded); it is evaluated as a
/// zero length, whose normalization `1 - b` is the smallest possible, so the
/// bound stays conservative.
#[must_use]
#[allow(clippy::cast_precision_loss)] // Term frequencies and lengths stay far below 2^24.
pub fn block_contribution(
    weight: f32,
    idf: f32,
    max_tf: u32,
    min_doc_len: u32,
    k1: f32,
    b: f32,
    avgdl: f32,
) -> f32 {
    weight * idf * saturation(max_tf, k1, length_norm(b, min_doc_len, avgdl))
}

#[cfg(test)]
mod tests {
    use super::{block_contribution, contribution, inverse_document_frequency, saturation};

    const EPSILON: f32 = 1e-6;

    #[test]
    fn idf_matches_the_lucene_form() {
        // N = 2, df = 2: ln(1 + 0.5 / 2.5) = ln(1.2).
        let idf = inverse_document_frequency(2, 2);
        assert!((idf - 0.182_321_56).abs() < EPSILON, "{idf}");
        assert_eq!(inverse_document_frequency(0, 0), 0.0);
        assert_eq!(inverse_document_frequency(10, 0), 0.0);
        assert!(inverse_document_frequency(10, 10) > 0.0);
    }

    #[test]
    fn saturation_matches_the_hand_computation() {
        // tf = 1, k1 = 1.2, norm = 1: 1 * 2.2 / 2.2 = 1.
        assert!((saturation(1, 1.2, 1.0) - 1.0).abs() < EPSILON);
        // tf = 2, k1 = 1.2, norm = 1: 2 * 2.2 / 3.2 = 1.375.
        assert!((saturation(2, 1.2, 1.0) - 1.375).abs() < EPSILON);
    }

    #[test]
    fn block_bound_dominates_every_posting_of_the_block() {
        let (idf, k1, b, avgdl, weight) = (0.5, 1.2, 0.75, 10.0, 2.0);
        let bound = block_contribution(weight, idf, 7, 3, k1, b, avgdl);
        for tf in 1..=7 {
            for length in 3..=400 {
                let actual = contribution(weight, idf, tf, k1, b, length, avgdl);
                assert!(
                    actual <= bound + EPSILON,
                    "tf {tf} len {length}: {actual} > {bound}"
                );
            }
        }
        // An unknown length (0) is the loosest normalization and still bounded.
        let unknown = block_contribution(weight, idf, 7, 0, k1, b, avgdl);
        assert!(unknown >= bound);
    }
}
