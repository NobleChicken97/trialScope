//! BM25F scoring over the field-aware in-memory index.
//!
//! BM25F extends BM25 to documents split into fields (for trials: title,
//! summary, eligibility text, ...). A query term `t` scores document `D` as
//!
//! ```text
//! score(D, t) = sum over fields f of
//!     w_f * idf(t) * tf(t, f, D) * (k1 + 1)
//!         / (tf(t, f, D) + k1 * (1 - b + b * |D_f| / avgdl_f))
//! ```
//!
//! where `w_f` is the field weight, `tf(t, f, D)` is the term frequency in
//! field `f`, `|D_f|` is the document length in field `f` and `avgdl_f` is the
//! average field length. Each field saturates independently and the saturated
//! scores are summed with their weights; a field with weight `0` contributes
//! nothing.
//!
//! The IDF is computed once per term over the whole collection
//! (`df(t)` counts a document once even when the term occurs in several
//! fields), which is the standard BM25F choice: a term is equally rare
//! regardless of where it occurs.
//!
//! Fields are identified by the `u8` ids given to
//! [`InMemoryIndex::add_document_fields`]. [`Bm25f::new`] takes one weight per
//! field id, in id order; fields at or beyond the end of the weight vector
//! score `0`.

// The public names (`bm25f::Bm25f`) are part of the crate API, so the
// module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::collections::BTreeMap;

use crate::bm25::{Bm25Params, ScoredDoc, top_k};
use crate::index::InMemoryIndex;

/// BM25F scorer over an [`InMemoryIndex`] built with
/// [`InMemoryIndex::add_document_fields`].
#[derive(Debug, Clone)]
pub struct Bm25f<'a> {
    index: &'a InMemoryIndex,
    params: Bm25Params,
    field_weights: Vec<f32>,
}

impl<'a> Bm25f<'a> {
    /// Creates a scorer with explicit parameters and one weight per field id.
    #[must_use]
    pub const fn new(
        index: &'a InMemoryIndex,
        params: Bm25Params,
        field_weights: Vec<f32>,
    ) -> Self {
        Self {
            index,
            params,
            field_weights,
        }
    }

    /// The parameters in use.
    #[must_use]
    pub const fn params(&self) -> Bm25Params {
        self.params
    }

    /// The field weights in use, indexed by field id.
    #[must_use]
    pub fn field_weights(&self) -> &[f32] {
        &self.field_weights
    }

    /// Inverse document frequency of `term` over the whole collection;
    /// `0.0` for terms not in the index.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Document counts stay far below 2^24; f32 is the scoring type.
    pub fn idf(&self, term: &str) -> f32 {
        let doc_count = self.index.doc_count();
        let df = self.index.document_frequency(term);
        if df == 0 || doc_count == 0 {
            return 0.0;
        }
        let n = doc_count as f32;
        let df = df as f32;
        (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
    }

    /// Scores every document containing `term` in at least one weighted
    /// field.
    ///
    /// Returns `(doc_id, contribution)` pairs sorted by document ID.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Term frequencies and lengths stay far below 2^24; f32 is the scoring type.
    pub fn score_term(&self, term: &str) -> Vec<(u32, f32)> {
        if self.index.postings(term).is_empty() {
            return Vec::new();
        }
        let idf = self.idf(term);
        let Bm25Params { k1, b } = self.params;
        let mut scores: BTreeMap<u32, f32> = BTreeMap::new();

        for (field, &weight) in self.field_weights.iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            let Ok(field) = u8::try_from(field) else {
                break;
            };
            let postings = self.index.field_postings(field, term);
            if postings.is_empty() {
                continue;
            }
            let average_length = self.index.average_field_length(field);
            for posting in postings {
                let Some(length) = self.index.field_length(field, posting.doc_id) else {
                    continue;
                };
                let tf = posting.tf as f32;
                let length_norm = if average_length > 0.0 {
                    1.0 - b + b * (length as f32 / average_length)
                } else {
                    1.0
                };
                let contribution = weight * idf * tf * (k1 + 1.0) / (tf + k1 * length_norm);
                *scores.entry(posting.doc_id).or_insert(0.0) += contribution;
            }
        }

        scores.into_iter().collect()
    }

    /// Returns the `k` highest-scoring documents for `query_terms`.
    ///
    /// Ordering is deterministic: score descending, then document ID
    /// ascending. Repeated query terms are scored once per occurrence.
    #[must_use]
    pub fn search(&self, query_terms: &[String], k: usize) -> Vec<ScoredDoc> {
        if k == 0 || query_terms.is_empty() {
            return Vec::new();
        }
        let mut scores: BTreeMap<u32, f32> = BTreeMap::new();
        for term in query_terms {
            for (doc_id, contribution) in self.score_term(term) {
                *scores.entry(doc_id).or_insert(0.0) += contribution;
            }
        }
        top_k(&scores, k)
    }
}

#[cfg(test)]
mod tests {
    use super::Bm25f;
    use crate::bm25::{Bm25, Bm25Params};
    use crate::index::InMemoryIndex;

    const TOLERANCE: f32 = 1e-6;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= TOLERANCE,
            "expected {expected}, got {actual}"
        );
    }

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// Two fields over two documents:
    ///
    /// | doc | title          | body            |
    /// |-----|----------------|-----------------|
    /// | 1   | `apple`        | `apple banana`  |
    /// | 2   | `banana`       | `apple apple`   |
    ///
    /// Field 0: lengths 1 and 1, average 1. Field 1: lengths 2 and 2,
    /// average 2. `N = 2`, `df(apple) = 2`, `df(banana) = 2`.
    fn corpus() -> InMemoryIndex {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(1, &[(0, "apple"), (1, "apple banana")]);
        index.add_document_fields(2, &[(0, "banana"), (1, "apple apple")]);
        index
    }

    /// Hand computation with `k1 = 1.2`, `b = 0.75`, weights `[2.0, 1.0]`:
    ///
    /// ```text
    /// N = 2, df = 2, idf = ln(1 + 0.5 / 2.5) = ln(1.2) = 0.1823215567939546
    /// field 0: avgdl = 1, norm(d1) = norm(d2) = 0.25 + 0.75 = 1.0
    /// field 1: avgdl = 2, norm(d1) = norm(d2) = 0.25 + 0.75 = 1.0
    ///
    /// apple/d1: title 2.0 * idf * 1 * 2.2 / 2.2 = 2.0 * idf
    ///           body  1.0 * idf * 1 * 2.2 / 2.2 = 1.0 * idf   -> 3.0 * idf
    /// apple/d2: body  1.0 * idf * 2 * 2.2 / (2 + 1.2) = 1.375 * idf
    /// banana/d1: body 1.0 * idf * 1 * 2.2 / 2.2 = 1.0 * idf
    /// banana/d2: title 2.0 * idf * 1 * 2.2 / 2.2 = 2.0 * idf
    /// ```
    #[test]
    fn scores_match_hand_computation() {
        let index = corpus();
        let bm25f = Bm25f::new(&index, Bm25Params::default(), vec![2.0, 1.0]);
        let idf = bm25f.idf("apple");
        assert_close(idf, 0.182_321_56);

        let results = bm25f.search(&terms(&["apple"]), 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].doc_id, 1);
        assert_close(results[0].score, 3.0 * idf);
        assert_eq!(results[1].doc_id, 2);
        assert_close(results[1].score, 1.375 * idf);

        let banana = bm25f.score_term("banana");
        assert_eq!(banana.len(), 2);
        assert_close(banana[0].1, 1.0 * idf);
        assert_close(banana[1].1, 2.0 * idf);
    }

    #[test]
    fn weights_scale_and_zero_out_fields() {
        let index = corpus();
        let title_only = Bm25f::new(&index, Bm25Params::default(), vec![1.0, 0.0]);
        let results = title_only.search(&terms(&["apple"]), 10);
        assert_eq!(results.len(), 1, "apple is only in doc 1's title");
        assert_eq!(results[0].doc_id, 1);

        let body_only = Bm25f::new(&index, Bm25Params::default(), vec![0.0, 1.0]);
        let results = body_only.search(&terms(&["apple"]), 10);
        assert_eq!(
            results.iter().map(|doc| doc.doc_id).collect::<Vec<_>>(),
            vec![2, 1]
        );
    }

    #[test]
    fn missing_weights_score_nothing() {
        let index = corpus();
        let no_weights = Bm25f::new(&index, Bm25Params::default(), vec![]);
        assert!(no_weights.search(&terms(&["apple"]), 10).is_empty());

        let short = Bm25f::new(&index, Bm25Params::default(), vec![0.0]);
        assert!(short.search(&terms(&["apple"]), 10).is_empty());
    }

    #[test]
    fn single_field_matches_plain_bm25() {
        let mut fielded = InMemoryIndex::new();
        fielded.add_document_fields(0, &[(0, "apple banana apple")]);
        fielded.add_document_fields(1, &[(0, "apple carrot")]);
        let mut plain = InMemoryIndex::new();
        plain.add_document(0, "apple banana apple");
        plain.add_document(1, "apple carrot");

        let bm25 = Bm25::new(&plain, Bm25Params::default());
        let bm25f = Bm25f::new(&fielded, Bm25Params::default(), vec![1.0]);
        assert_eq!(
            bm25f.search(&terms(&["apple", "banana"]), 10),
            bm25.search(&terms(&["apple", "banana"]), 10)
        );
    }

    #[test]
    fn ties_break_by_document_id() {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(7, &[(0, "tie")]);
        index.add_document_fields(3, &[(0, "tie")]);
        let bm25f = Bm25f::new(&index, Bm25Params::default(), vec![1.0]);

        let results = bm25f.search(&terms(&["tie"]), 10);
        assert_eq!(
            results.iter().map(|doc| doc.doc_id).collect::<Vec<_>>(),
            vec![3, 7]
        );
        assert_close(results[0].score, results[1].score);
    }

    #[test]
    fn empty_and_unknown_queries_return_nothing() {
        let index = corpus();
        let bm25f = Bm25f::new(&index, Bm25Params::default(), vec![1.0, 1.0]);

        assert!(bm25f.search(&[], 10).is_empty());
        assert!(bm25f.search(&terms(&["apple"]), 0).is_empty());
        assert!(bm25f.search(&terms(&["zebra"]), 10).is_empty());
        assert!(bm25f.score_term("zebra").is_empty());
        assert!(bm25f.search(&terms(&["zebra", "apple"]), 10).len() == 2);
    }

    #[test]
    fn empty_index_scores_nothing() {
        let index = InMemoryIndex::new();
        let bm25f = Bm25f::new(&index, Bm25Params::default(), vec![1.0]);
        assert_close(bm25f.idf("apple"), 0.0);
        assert!(bm25f.search(&terms(&["apple"]), 10).is_empty());
    }
}
