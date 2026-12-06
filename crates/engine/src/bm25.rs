//! BM25 scoring over the in-memory index.
//!
//! BM25 scores a document `D` for a term `t` as
//!
//! ```text
//! idf(t) * tf * (k1 + 1) / (tf + k1 * (1 - b + b * |D| / avgdl))
//! idf(t) = ln(1 + (N - df(t) + 0.5) / (df(t) + 0.5))
//! ```
//!
//! where `tf` is the term frequency in `D`, `|D|` is the document length in
//! tokens, `avgdl` is the average document length, `N` is the number of
//! documents and `df(t)` is the number of documents containing `t`. The IDF
//! is the Lucene form, which is non-negative for every term.
//!
//! Scores are summed over query terms. A term repeated in the query is
//! scored once per occurrence, so `["asthma", "asthma"]` doubles its
//! contribution: the query is treated as a bag of terms, matching how a
//! repeated clause behaves in a boolean query.
//!
//! # Phrase scoring
//!
//! A quoted phrase is scored by its exact consecutive occurrences:
//!
//! ```text
//! phrase_score(D, P) = pf(D, P) * sum over t in P of idf(t)
//! ```
//!
//! where `pf(D, P)` is the number of positions `p` at which `P[0]` occurs at
//! `p`, `P[1]` at `p + 1`, and so on (see
//! [`InMemoryIndex::phrase_matches`]). The IDF sum weights a phrase by the
//! rarity of its terms; there is deliberately no second saturation term, so
//! the phrase feature stays additive with the per-term BM25 contributions and
//! easy to explain. [`Bm25::search_with_phrases`] sums both.

// The public names (`bm25::Bm25`, `bm25::Bm25Params`) are part of the crate
// API, so the module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap};

use crate::index::InMemoryIndex;
use crate::query::Query;

/// BM25 free parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bm25Params {
    /// Term-frequency saturation: higher values let repeated terms matter
    /// more.
    pub k1: f32,
    /// Length-normalization strength in `[0, 1]`; `0` disables it.
    pub b: f32,
}

impl Default for Bm25Params {
    /// The common IR defaults: `k1 = 1.2`, `b = 0.75`.
    fn default() -> Self {
        Self { k1: 1.2, b: 0.75 }
    }
}

impl Bm25Params {
    /// Alternative parameters: `k1 = 0.9`, `b = 0.4`.
    #[must_use]
    pub const fn lucene_default() -> Self {
        Self { k1: 0.9, b: 0.4 }
    }
}

/// One ranked document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoredDoc {
    /// Document identifier.
    pub doc_id: u32,
    /// BM25 score summed over all query terms.
    pub score: f32,
}

/// BM25 scorer over an [`InMemoryIndex`].
#[derive(Debug, Clone, Copy)]
pub struct Bm25<'a> {
    index: &'a InMemoryIndex,
    params: Bm25Params,
}

impl<'a> Bm25<'a> {
    /// Creates a scorer with explicit parameters.
    #[must_use]
    pub const fn new(index: &'a InMemoryIndex, params: Bm25Params) -> Self {
        Self { index, params }
    }

    /// The parameters in use.
    #[must_use]
    pub const fn params(&self) -> Bm25Params {
        self.params
    }

    /// Inverse document frequency of `term`; `0.0` for terms not in the
    /// index.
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

    /// Scores every document containing `term`.
    ///
    /// Returns `(doc_id, contribution)` pairs sorted by document ID. These
    /// per-term contributions are what an explanation view displays and what
    /// [`search`](Self::search) sums.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Term frequencies and lengths stay far below 2^24; f32 is the scoring type.
    pub fn score_term(&self, term: &str) -> Vec<(u32, f32)> {
        let postings = self.index.postings(term);
        if postings.is_empty() {
            return Vec::new();
        }
        let idf = self.idf(term);
        let average_length = self.index.average_document_length();
        let Bm25Params { k1, b } = self.params;

        postings
            .iter()
            .filter_map(|posting| {
                let length = self.index.doc_length(posting.doc_id)?;
                let tf = posting.tf as f32;
                let length_norm = if average_length > 0.0 {
                    1.0 - b + b * (length as f32 / average_length)
                } else {
                    1.0
                };
                let contribution = idf * tf * (k1 + 1.0) / (tf + k1 * length_norm);
                Some((posting.doc_id, contribution))
            })
            .collect()
    }

    /// Upper bound on the BM25 contribution of one posting block.
    ///
    /// `max_tf` and `min_doc_len` summarize a block of postings: exactly the raw
    /// statistics the segment block index stores (the indexer's `BlockMeta`).
    /// A posting's contribution grows with its term frequency and shrinks as
    /// its length normalization grows, and the normalization grows with the
    /// document length, so evaluating the formula at the block's largest tf and
    /// *smallest* document length dominates every posting in the block.
    ///
    /// This is what a segment-backed Block-Max WAND uses: the index stores the
    /// raw statistics because `k1`, `b`, the IDF and the average length are
    /// only known at query time, and this method turns them into the bound with
    /// the same formula [`score_term`](Self::score_term) uses.
    ///
    /// Returns `None` when either statistic is unknown (`0`): a caller must
    /// then fall back to the term's own maximum.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Term frequencies and lengths stay far below 2^24.
    pub fn block_max_score(&self, idf: f32, max_tf: u32, min_doc_len: u32) -> Option<f32> {
        if max_tf == 0 || min_doc_len == 0 {
            return None;
        }
        let average_length = self.index.average_document_length();
        let Bm25Params { k1, b } = self.params;
        let tf = max_tf as f32;
        let length_norm = if average_length > 0.0 {
            1.0 - b + b * (min_doc_len as f32 / average_length)
        } else {
            1.0
        };
        Some(idf * tf * (k1 + 1.0) / (tf + k1 * length_norm))
    }

    /// Scores every document containing the phrase `terms` consecutively.
    ///
    /// The contribution is `pf * sum(idf(t))`: the number of exact phrase
    /// occurrences times the summed IDF of the phrase terms (see the
    /// [module docs](self#phrase-scoring)). Returns `(doc_id, contribution)`
    /// pairs sorted by document ID; an empty phrase or an unknown term yields
    /// no matches.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Phrase counts stay far below 2^24; f32 is the scoring type.
    pub fn score_phrase(&self, terms: &[String]) -> Vec<(u32, f32)> {
        if terms.is_empty() {
            return Vec::new();
        }
        let idf_sum: f32 = terms.iter().map(|term| self.idf(term)).sum();
        self.index
            .phrase_matches(terms)
            .into_iter()
            .map(|(doc_id, phrase_frequency)| (doc_id, phrase_frequency as f32 * idf_sum))
            .collect()
    }

    /// Returns the `k` highest-scoring documents for free-text `terms` plus
    /// exact `phrases`.
    ///
    /// Each term contributes its BM25 score and each phrase its phrase score;
    /// ordering is deterministic (score descending, then document ID
    /// ascending).
    #[must_use]
    pub fn search_with_phrases(
        &self,
        terms: &[String],
        phrases: &[Vec<String>],
        k: usize,
    ) -> Vec<ScoredDoc> {
        if k == 0 || (terms.is_empty() && phrases.is_empty()) {
            return Vec::new();
        }

        let mut scores: BTreeMap<u32, f32> = BTreeMap::new();
        for term in terms {
            for (doc_id, contribution) in self.score_term(term) {
                *scores.entry(doc_id).or_insert(0.0) += contribution;
            }
        }
        for phrase in phrases {
            for (doc_id, contribution) in self.score_phrase(phrase) {
                *scores.entry(doc_id).or_insert(0.0) += contribution;
            }
        }
        top_k(&scores, k)
    }

    /// Returns the `k` highest-scoring documents for `query_terms`.
    ///
    /// Ordering is deterministic: score descending, then document ID
    /// ascending. Repeated query terms are scored once per occurrence.
    /// Selection uses a bounded min-heap, so memory beyond the accumulated
    /// scores is `O(k)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_engine::bm25::{Bm25, Bm25Params};
    /// use browspriv_engine::index::InMemoryIndex;
    ///
    /// let mut index = InMemoryIndex::new();
    /// index.add_document(1, "asthma inhaler");
    /// index.add_document(2, "asthma control study");
    ///
    /// let query = vec!["asthma".to_string()];
    /// let results = Bm25::new(&index, Bm25Params::default()).search(&query, 2);
    /// assert_eq!(results.len(), 2);
    /// assert!(results[0].score >= results[1].score);
    /// ```
    #[must_use]
    pub fn search(&self, query_terms: &[String], k: usize) -> Vec<ScoredDoc> {
        self.search_with_phrases(query_terms, &[], k)
    }

    /// Scores the positive free-text clauses of a parsed `query`.
    ///
    /// [`Clause::Term`](crate::Clause) clauses contribute BM25, and
    /// [`Clause::Phrase`](crate::Clause) clauses contribute exact phrase
    /// scores via [`Bm25::score_phrase`]. Field filters and negated clauses
    /// are ignored here; applying them needs the index-wide document set and
    /// is the caller's job.
    #[must_use]
    pub fn search_query(&self, query: &Query, k: usize) -> Vec<ScoredDoc> {
        let (terms, phrases) = query.text_terms();
        self.search_with_phrases(&terms, &phrases, k)
    }
}

/// Selects the `k` best documents from accumulated `scores`.
pub(crate) fn top_k(scores: &BTreeMap<u32, f32>, k: usize) -> Vec<ScoredDoc> {
    let mut heap: BinaryHeap<Reverse<RankKey>> = BinaryHeap::with_capacity(k.min(scores.len()));
    for (&doc_id, &score) in scores {
        let candidate = RankKey { score, doc_id };
        if heap.len() == k {
            let worst = heap.peek().map(|Reverse(key)| *key);
            if worst.is_some_and(|worst| candidate <= worst) {
                continue;
            }
            let _ = heap.pop();
        }
        heap.push(Reverse(candidate));
    }

    let mut results: Vec<ScoredDoc> = heap
        .into_iter()
        .map(|Reverse(key)| ScoredDoc {
            doc_id: key.doc_id,
            score: key.score,
        })
        .collect();
    results.sort_unstable_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });
    results
}

/// Total order used by the bounded heap: better candidates compare greater.
///
/// Higher scores win; on equal scores the smaller document ID wins. `f32`
/// has no `Ord`, so scores are compared with `total_cmp`, which is a total
/// order even for `NaN` (the scorer never produces one).
#[derive(Debug, Clone, Copy)]
pub(crate) struct RankKey {
    pub(crate) score: f32,
    pub(crate) doc_id: u32,
}

impl Ord for RankKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .total_cmp(&other.score)
            .then_with(|| other.doc_id.cmp(&self.doc_id))
    }
}

impl PartialOrd for RankKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for RankKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for RankKey {}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Bm25, Bm25Params};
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

    /// Three documents with hand-computable statistics:
    ///
    /// | doc | text                   | length | apple | banana | carrot |
    /// |-----|------------------------|--------|-------|--------|--------|
    /// | 1   | `apple banana apple`   | 3      | 2     | 1      | 0      |
    /// | 2   | `apple carrot`         | 2      | 1     | 0      | 1      |
    /// | 3   | `banana carrot carrot` | 3      | 0     | 1      | 2      |
    ///
    /// `N = 3`, total tokens `8`, `avgdl = 8/3`, and
    /// `df(apple) = df(banana) = 2`.
    fn corpus() -> InMemoryIndex {
        let mut index = InMemoryIndex::new();
        index.add_document(1, "apple banana apple");
        index.add_document(2, "apple carrot");
        index.add_document(3, "banana carrot carrot");
        index
    }

    /// Hand computation with the default `k1 = 1.2`, `b = 0.75`:
    ///
    /// ```text
    /// N = 3, avgdl = 8/3
    /// idf(apple) = idf(banana) = ln(1 + (3 - 2 + 0.5) / (2 + 0.5))
    ///                          = ln(1.6) = 0.47000362924573563
    /// norm(d1) = norm(d3) = 1 - 0.75 + 0.75 * 3 / (8/3)
    ///                     = 0.25 + 0.84375 = 1.09375
    /// norm(d2)            = 1 - 0.75 + 0.75 * 2 / (8/3)
    ///                     = 0.25 + 0.5625 = 0.8125
    ///
    /// apple/d1  tf=2: 2 * 2.2 / (2 + 1.2 * 1.09375) = 4.4 / 3.3125 = 1.3283018867924528
    /// apple/d2  tf=1: 1 * 2.2 / (1 + 1.2 * 0.8125)  = 2.2 / 1.975  = 1.113924050632911
    /// banana/d1 tf=1: 2.2 / (1 + 1.2 * 1.09375)     = 2.2 / 2.3125 = 0.9513513513513514
    /// banana/d3 tf=1: same as banana/d1                             = 0.9513513513513514
    ///
    /// score(d1) = ln(1.6) * (1.3283018867924528 + 0.9513513513513514) = 1.0714452953493814
    /// score(d2) = ln(1.6) * 1.113924050632911                         = 0.5235483465015789
    /// score(d3) = ln(1.6) * 0.9513513513513514                        = 0.4471385878229701
    /// ```
    #[test]
    fn scores_match_hand_computation() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let results = bm25.search(&terms(&["apple", "banana"]), 10);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].doc_id, 1);
        assert_close(results[0].score, 1.071_445_3);
        assert_eq!(results[1].doc_id, 2);
        assert_close(results[1].score, 0.523_548_35);
        assert_eq!(results[2].doc_id, 3);
        assert_close(results[2].score, 0.447_138_6);
    }

    /// The block bound must dominate every posting's contribution, for several
    /// parameter sets: Block-Max WAND may prune with it but must never lose a
    /// hit. The statistics are the ones a segment block entry stores.
    #[test]
    fn block_max_score_bounds_every_posting() {
        let index = corpus();
        for params in [Bm25Params::default(), Bm25Params::lucene_default()] {
            let bm25 = Bm25::new(&index, params);
            for term in ["apple", "banana", "carrot"] {
                let idf = bm25.idf(term);
                let contributions = bm25.score_term(term);
                let postings = index.postings(term);
                assert_eq!(postings.len(), contributions.len());
                let max_tf = postings
                    .iter()
                    .map(|posting| posting.tf)
                    .max()
                    .expect("the term has postings");
                let min_doc_len = postings
                    .iter()
                    .filter_map(|posting| index.doc_length(posting.doc_id))
                    .min()
                    .expect("every posting has a length");
                let bound = bm25
                    .block_max_score(idf, max_tf, min_doc_len)
                    .expect("the statistics are known");
                let best = contributions
                    .iter()
                    .map(|&(_, contribution)| contribution)
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(
                    bound + TOLERANCE >= best,
                    "term {term}, params {params:?}: bound {bound} is below the best contribution {best}"
                );
            }
        }
        // Unknown statistics (zero) have no bound.
        let bm25 = Bm25::new(&index, Bm25Params::default());
        assert_eq!(bm25.block_max_score(1.0, 0, 10), None);
        assert_eq!(bm25.block_max_score(1.0, 10, 0), None);
    }

    /// Hand computation with `lucene_default()`: `k1 = 0.9`, `b = 0.4`.
    ///
    /// ```text
    /// norm(d1) = norm(d3) = 0.6 + 0.4 * 9/8 = 1.05
    /// norm(d2)            = 0.6 + 0.4 * 6/8 = 0.9
    ///
    /// apple/d1  tf=2: 2 * 1.9 / (2 + 0.9 * 1.05) = 3.8 / 2.945
    /// apple/d2  tf=1: 1 * 1.9 / (1 + 0.9 * 0.9)  = 1.9 / 1.81
    /// banana/d1 tf=1: 1.9 / (1 + 0.9 * 1.05)     = 1.9 / 1.945
    /// banana/d3 tf=1: 1.9 / 1.945
    ///
    /// score(d1) = ln(1.6) * (3.8/2.945 + 1.9/1.945) = 1.0655858050898424
    /// score(d2) = ln(1.6) * 1.9/1.81                = 0.49337397545132466
    /// score(d3) = ln(1.6) * 1.9/1.945               = 0.45912950928889334
    /// ```
    #[test]
    fn lucene_parameters_change_scores() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::lucene_default());

        let results = bm25.search(&terms(&["apple", "banana"]), 10);
        let ids: Vec<u32> = results.iter().map(|result| result.doc_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_close(results[0].score, 1.065_585_8);
        assert_close(results[1].score, 0.493_374);
        assert_close(results[2].score, 0.459_129_5);
    }

    #[test]
    fn ties_break_by_document_id() {
        let mut index = InMemoryIndex::new();
        index.add_document(7, "tie term");
        index.add_document(3, "tie term");
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let top_one = bm25.search(&terms(&["tie"]), 1);
        assert_eq!(top_one.len(), 1);
        assert_eq!(top_one[0].doc_id, 3);

        let both = bm25.search(&terms(&["tie"]), 2);
        let ids: Vec<u32> = both.iter().map(|result| result.doc_id).collect();
        assert_eq!(ids, vec![3, 7]);
        assert_close(both[0].score, both[1].score);
    }

    #[test]
    fn empty_query_returns_nothing() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        assert!(bm25.search(&[], 5).is_empty());
    }

    #[test]
    fn unknown_terms_are_ignored() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        assert!(bm25.score_term("zebra").is_empty());
        assert!(bm25.search(&terms(&["zebra"]), 5).is_empty());
        assert_eq!(bm25.search(&terms(&["zebra", "apple"]), 5).len(), 2);
    }

    #[test]
    fn k_larger_than_corpus_returns_all_matches() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let results = bm25.search(&terms(&["apple"]), 100);
        let ids: Vec<u32> = results.iter().map(|result| result.doc_id).collect();
        assert_eq!(ids, vec![1, 2]);

        assert!(bm25.search(&terms(&["apple"]), 0).is_empty());
    }

    #[test]
    fn repeated_query_terms_double_their_contribution() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let single = bm25.search(&terms(&["apple"]), 10);
        let doubled = bm25.search(&terms(&["apple", "apple"]), 10);
        assert_eq!(single.len(), doubled.len());
        for (one, two) in single.iter().zip(&doubled) {
            assert_eq!(one.doc_id, two.doc_id);
            assert_close(two.score, 2.0 * one.score);
        }
    }

    #[test]
    fn search_sums_term_contributions() {
        let index = corpus();
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let score = bm25
            .search(&terms(&["apple", "banana"]), 10)
            .into_iter()
            .find(|doc| doc.doc_id == 1)
            .map(|doc| doc.score)
            .expect("document 1 contains both terms");
        let contributions: f32 = bm25
            .score_term("apple")
            .into_iter()
            .chain(bm25.score_term("banana"))
            .filter(|(doc_id, _)| *doc_id == 1)
            .map(|(_, contribution)| contribution)
            .sum();
        assert_close(score, contributions);
    }

    #[test]
    fn phrase_score_is_frequency_times_idf_sum() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast cancer breast cancer");
        index.add_document(1, "breast tissue cancer");
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let phrase = terms(&["breast", "cancer"]);
        let scores = bm25.score_phrase(&phrase);
        assert_eq!(scores.len(), 1, "only document 0 has the phrase");
        assert_eq!(scores[0].0, 0);
        let idf_sum = bm25.idf("breast") + bm25.idf("cancer");
        assert_close(scores[0].1, 2.0 * idf_sum);
    }

    #[test]
    fn phrase_score_needs_consecutive_known_terms() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast tissue cancer");
        let bm25 = Bm25::new(&index, Bm25Params::default());

        assert!(bm25.score_phrase(&terms(&["breast", "cancer"])).is_empty());
        assert!(bm25.score_phrase(&terms(&["breast", "missing"])).is_empty());
        assert!(bm25.score_phrase(&[]).is_empty());
    }

    #[test]
    fn search_with_phrases_adds_term_and_phrase_contributions() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast cancer screening");
        index.add_document(1, "breast cancer");
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let phrase = vec![terms(&["breast", "cancer"])];
        let combined = bm25.search_with_phrases(&terms(&["screening"]), &phrase, 10);
        assert_eq!(
            combined.iter().map(|doc| doc.doc_id).collect::<Vec<_>>(),
            vec![0, 1]
        );

        let phrase_scores: BTreeMap<u32, f32> = bm25.score_phrase(&phrase[0]).into_iter().collect();
        let term_scores: BTreeMap<u32, f32> = bm25.score_term("screening").into_iter().collect();
        assert_close(combined[0].score, phrase_scores[&0] + term_scores[&0]);
        assert_close(combined[1].score, phrase_scores[&1]);

        assert!(bm25.search_with_phrases(&[], &[], 10).is_empty());
        assert!(
            bm25.search_with_phrases(&terms(&["apple"]), &phrase, 0)
                .is_empty()
        );
    }

    #[test]
    fn search_query_scores_phrase_clauses() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "breast cancer screening");
        index.add_document(1, "breast tissue cancer");
        index.add_document(2, "screening");
        let bm25 = Bm25::new(&index, Bm25Params::default());

        let query = crate::query::parse("\"breast cancer\" screening");
        let results = bm25.search_query(&query, 10);
        assert_eq!(
            results.iter().map(|doc| doc.doc_id).collect::<Vec<_>>(),
            vec![0, 2]
        );

        let (terms, phrases) = query.text_terms();
        assert_eq!(
            bm25.search_query(&query, 10),
            bm25.search_with_phrases(&terms, &phrases, 10)
        );
    }
}
