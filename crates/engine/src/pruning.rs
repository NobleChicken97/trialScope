//! Dynamic pruning retrieval: WAND, `MaxScore` and Block-Max WAND.
//!
//! The exhaustive reference is [`Bm25::search`]. All strategies return the
//! same top-k as it: the same document IDs, the same order (score descending,
//! then document ID ascending) and scores that agree within `1e-6`. They
//! reach that result while fully scoring fewer documents, which the
//! [`PruningStats`] counters expose to the tests.
//!
//! # Upper bounds
//!
//! For one occurrence of a query term `t`, let `c(t, d)` be its contribution
//! to document `d`, exactly as [`Bm25::score_term`] computes it. The per-term
//! upper bound is the maximum contribution over the whole posting list:
//!
//! ```text
//! ub(t) = max over d in postings(t) of c(t, d)
//! ```
//!
//! A term repeated in the query has one cursor per occurrence, so its bound
//! is counted once per occurrence as well.
//!
//! For any document `d` and any subset `S` of the query terms:
//!
//! ```text
//! score(d) = sum over t of c(t, d)
//!          <= sum over t in S of c(t, d) + sum over t not in S of ub(t)
//! ```
//!
//! because a term outside `S` contributes at most its upper bound.
//!
//! # Why the result is exact
//!
//! Both strategies keep the k-th best score found so far as a threshold and
//! discard a document only when its upper bound is safely below that
//! threshold. Such a document cannot enter the top-k: every document already
//! in the heap scores at least the threshold, and a tie would not help it
//! either because ties are broken by document ID and a document that can
//! reach the threshold is still scored. The threshold only rises, so a
//! document discarded now could not have entered the final result either.
//!
//! WAND skips whole ranges of documents: the pivot is the first cursor whose
//! prefix of upper bounds reaches the threshold, and every cursor before it
//! is advanced directly to the pivot document. `MaxScore` keeps the terms with
//! the largest bounds "essential", always scores those, and evaluates the
//! remaining terms only when the partial score plus their bounds can still
//! reach the threshold.
//!
//! `BlockMaxWand` adds a block-level bound to the same pivot logic: postings
//! are grouped in blocks of [`BLOCK_SIZE`], each block records the maximum
//! contribution it contains, and a pivot document whose block-level bound
//! cannot reach the threshold is skipped by jumping every cursor at it past
//! its block. Block maxima never exceed a term's overall maximum, so the bound
//! is tighter than WAND's and prunes at least as much.
//!
//! Contributions for a document are summed in query-term order, the same
//! order the exhaustive scorer accumulates them, so scores agree beyond the
//! `1e-6` the tests require.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::bm25::{Bm25, Bm25Params, RankKey, ScoredDoc};
use crate::index::InMemoryIndex;

/// Relative slack used when comparing an upper bound with the threshold.
///
/// Bounds are accumulated in `f64`, while a document's score is the `f32`
/// sum of its contributions and can round a few ULPs above the exact
/// mathematical sum. The slack makes pruning conservative: a document is
/// discarded only when even that rounding cannot lift it to the threshold.
const BOUND_SLACK: f64 = 1e-5;

/// Work counters for one pruning search.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruningStats {
    /// Number of documents whose full score was computed.
    ///
    /// The exhaustive scorer computes this for every matching document, so a
    /// smaller count proves that pruning skipped work.
    pub docs_scored: usize,
}

/// Number of postings per block, mirroring the segment block layout.
///
/// The indexer writes one block index entry per 128 postings of a term's
/// posting list (`browspriv_indexer::POSTINGS_PER_BLOCK`), and a segment-backed
/// Block-Max WAND reads those entries. The engine crate does not depend on the
/// indexer, so the constant is repeated here; both are documented as the same
/// layout.
const BLOCK_SIZE: usize = 128;

/// One query-term occurrence: its posting contributions and a position.
///
/// [`Bm25::score_term`] yields `(doc_id, contribution)` pairs sorted by
/// document ID, so a cursor is a sorted iterator with a known upper bound and
/// a block index over its postings.
struct TermCursor {
    /// Position of the term in the query, used to sum contributions in the
    /// same order as the exhaustive scorer.
    term_index: usize,
    /// `(doc_id, contribution)` pairs, sorted by document ID.
    postings: Vec<(u32, f32)>,
    /// Current position in `postings`.
    position: usize,
    /// Maximum contribution over the whole posting list.
    upper_bound: f32,
    /// Maximum contribution per [`BLOCK_SIZE`]-posting block.
    block_max: Vec<f32>,
}

impl TermCursor {
    /// Wraps a term's contributions; `None` for a term absent from the
    /// index.
    fn new(term_index: usize, postings: Vec<(u32, f32)>) -> Option<Self> {
        if postings.is_empty() {
            return None;
        }
        let upper_bound = postings
            .iter()
            .map(|&(_, contribution)| contribution)
            .fold(f32::NEG_INFINITY, f32::max);
        let block_max = postings
            .chunks(BLOCK_SIZE)
            .map(|block| {
                block
                    .iter()
                    .map(|&(_, contribution)| contribution)
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .collect();
        Some(Self {
            term_index,
            postings,
            position: 0,
            upper_bound,
            block_max,
        })
    }

    fn is_exhausted(&self) -> bool {
        self.position >= self.postings.len()
    }

    fn doc_id(&self) -> u32 {
        self.postings[self.position].0
    }

    fn contribution(&self) -> f32 {
        self.postings[self.position].1
    }

    fn advance(&mut self) {
        self.position += 1;
    }

    /// Moves to the first posting with `doc_id >= target`.
    fn advance_to(&mut self, target: u32) {
        let remaining = &self.postings[self.position..];
        self.position += remaining.partition_point(|&(doc_id, _)| doc_id < target);
    }

    /// Upper bound on the contribution of any posting in the cursor's current
    /// block.
    fn block_bound(&self) -> f32 {
        self.block_max[self.position / BLOCK_SIZE]
    }

    /// Doc id of the last posting in the cursor's current block.
    fn block_end(&self) -> u32 {
        let end = ((self.position / BLOCK_SIZE + 1) * BLOCK_SIZE).min(self.postings.len());
        self.postings[end - 1].0
    }
}

/// Bounded min-heap of the best documents seen so far.
///
/// The ordering is the exhaustive scorer's: higher scores are better and, on
/// equal scores, smaller document IDs are better.
struct TopK {
    k: usize,
    heap: BinaryHeap<Reverse<RankKey>>,
}

impl TopK {
    fn new(k: usize) -> Self {
        Self {
            k,
            heap: BinaryHeap::with_capacity(k),
        }
    }

    /// The k-th best score so far, or `-inf` while the heap is not full.
    fn threshold(&self) -> f32 {
        if self.k > 0 && self.heap.len() == self.k {
            self.heap
                .peek()
                .map_or(f32::NEG_INFINITY, |Reverse(key)| key.score)
        } else {
            f32::NEG_INFINITY
        }
    }

    fn offer(&mut self, doc_id: u32, score: f32) {
        if self.k == 0 {
            return;
        }
        let candidate = RankKey { score, doc_id };
        if self.heap.len() == self.k {
            let worst = self.heap.peek().map(|Reverse(key)| *key);
            if worst.is_some_and(|worst| candidate <= worst) {
                return;
            }
            let _ = self.heap.pop();
        }
        self.heap.push(Reverse(candidate));
    }

    fn into_sorted(self) -> Vec<ScoredDoc> {
        let mut results: Vec<ScoredDoc> = self
            .heap
            .into_iter()
            .map(|Reverse(key)| ScoredDoc {
                doc_id: key.doc_id,
                score: key.score,
            })
            .collect();
        results.sort_unstable_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.doc_id.cmp(&right.doc_id))
        });
        results
    }
}

/// Whether `bound` is safely below `threshold`.
///
/// A threshold of `-inf` (heap not full) is never above any bound.
fn below_threshold(bound: f64, threshold: f32) -> bool {
    let slack = BOUND_SLACK * (1.0 + bound.abs());
    bound < f64::from(threshold) - slack
}

/// Builds one cursor per query-term occurrence that exists in the index.
fn term_cursors(bm25: &Bm25<'_>, query_terms: &[String]) -> Vec<TermCursor> {
    query_terms
        .iter()
        .enumerate()
        .filter_map(|(term_index, term)| TermCursor::new(term_index, bm25.score_term(term)))
        .collect()
}

/// Sums contributions in query-term order, matching the exhaustive scorer's
/// accumulation order.
fn canonical_score(mut contributions: Vec<(usize, f32)>) -> f32 {
    contributions.sort_unstable_by_key(|&(term_index, _)| term_index);
    contributions
        .iter()
        .fold(0.0, |total, &(_, contribution)| total + contribution)
}

/// Advances every cursor positioned at `doc_id`.
fn advance_at(cursors: &mut [TermCursor], doc_id: u32) {
    for cursor in cursors {
        if !cursor.is_exhausted() && cursor.doc_id() == doc_id {
            cursor.advance();
        }
    }
}

/// WAND (Weak AND) retrieval.
///
/// Cursors are kept sorted by document ID. The pivot is the first cursor for
/// which the prefix of upper bounds reaches the threshold; documents before
/// it cannot reach the threshold and are skipped by advancing those cursors
/// straight to the pivot. When the pivot is the smallest current document,
/// that document is scored and every cursor at it advances.
#[derive(Debug, Clone, Copy)]
pub struct Wand<'a> {
    index: &'a InMemoryIndex,
    params: Bm25Params,
}

impl<'a> Wand<'a> {
    /// Creates a WAND retriever.
    #[must_use]
    pub const fn new(index: &'a InMemoryIndex, params: Bm25Params) -> Self {
        Self { index, params }
    }

    /// Returns the same top-k as [`Bm25::search`].
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_engine::bm25::{Bm25, Bm25Params};
    /// use browspriv_engine::index::InMemoryIndex;
    /// use browspriv_engine::pruning::Wand;
    ///
    /// let mut index = InMemoryIndex::new();
    /// index.add_document(1, "asthma inhaler");
    /// index.add_document(2, "asthma control study");
    ///
    /// let query = vec!["asthma".to_string()];
    /// let exhaustive = Bm25::new(&index, Bm25Params::default()).search(&query, 10);
    /// let pruned = Wand::new(&index, Bm25Params::default()).search(&query, 10);
    /// assert_eq!(pruned, exhaustive);
    /// ```
    #[must_use]
    pub fn search(&self, query_terms: &[String], k: usize) -> Vec<ScoredDoc> {
        self.search_with_stats(query_terms, k).0
    }

    /// Like [`search`](Self::search), also returning the work counters.
    #[must_use]
    pub fn search_with_stats(
        &self,
        query_terms: &[String],
        k: usize,
    ) -> (Vec<ScoredDoc>, PruningStats) {
        let bm25 = Bm25::new(self.index, self.params);
        let mut cursors = term_cursors(&bm25, query_terms);
        let mut top = TopK::new(k);
        let mut stats = PruningStats::default();
        if k == 0 || cursors.is_empty() {
            return (top.into_sorted(), stats);
        }
        loop {
            // Exhausted cursors sort to the back.
            cursors.sort_unstable_by_key(|cursor| {
                if cursor.is_exhausted() {
                    u64::MAX
                } else {
                    u64::from(cursor.doc_id())
                }
            });
            let threshold = top.threshold();
            let mut accumulated = 0.0_f64;
            let mut pivot = None;
            for cursor in cursors.iter().filter(|cursor| !cursor.is_exhausted()) {
                accumulated += f64::from(cursor.upper_bound);
                if !below_threshold(accumulated, threshold) {
                    pivot = Some(cursor.doc_id());
                    break;
                }
            }
            let Some(pivot) = pivot else {
                break;
            };
            let first = cursors
                .iter()
                .find(|cursor| !cursor.is_exhausted())
                .map(TermCursor::doc_id);
            if first == Some(pivot) {
                let contributions = cursors
                    .iter()
                    .filter(|cursor| !cursor.is_exhausted() && cursor.doc_id() == pivot)
                    .map(|cursor| (cursor.term_index, cursor.contribution()))
                    .collect();
                top.offer(pivot, canonical_score(contributions));
                stats.docs_scored += 1;
                advance_at(&mut cursors, pivot);
            } else {
                for cursor in &mut cursors {
                    if !cursor.is_exhausted() && cursor.doc_id() < pivot {
                        cursor.advance_to(pivot);
                    }
                }
            }
        }
        (top.into_sorted(), stats)
    }
}

/// `MaxScore` retrieval.
///
/// Terms are ordered by decreasing upper bound. The prefix of terms whose
/// bounds can still matter ("essential") is scored for every candidate
/// document; the remaining "non-essential" terms are scored only when the
/// partial score plus their bounds can reach the threshold. The split is
/// recomputed whenever the threshold rises.
#[derive(Debug, Clone, Copy)]
pub struct MaxScore<'a> {
    index: &'a InMemoryIndex,
    params: Bm25Params,
}

impl<'a> MaxScore<'a> {
    /// Creates a `MaxScore` retriever.
    #[must_use]
    pub const fn new(index: &'a InMemoryIndex, params: Bm25Params) -> Self {
        Self { index, params }
    }

    /// Returns the same top-k as [`Bm25::search`].
    #[must_use]
    pub fn search(&self, query_terms: &[String], k: usize) -> Vec<ScoredDoc> {
        self.search_with_stats(query_terms, k).0
    }

    /// Like [`search`](Self::search), also returning the work counters.
    #[must_use]
    pub fn search_with_stats(
        &self,
        query_terms: &[String],
        k: usize,
    ) -> (Vec<ScoredDoc>, PruningStats) {
        let bm25 = Bm25::new(self.index, self.params);
        let mut cursors = term_cursors(&bm25, query_terms);
        let mut top = TopK::new(k);
        let mut stats = PruningStats::default();
        if k == 0 || cursors.is_empty() {
            return (top.into_sorted(), stats);
        }
        cursors.sort_unstable_by(|left, right| {
            right
                .upper_bound
                .total_cmp(&left.upper_bound)
                .then_with(|| left.term_index.cmp(&right.term_index))
        });
        let total_upper: f64 = cursors
            .iter()
            .map(|cursor| f64::from(cursor.upper_bound))
            .sum();
        let mut essential_count = cursors.len();
        let mut split_for: Option<f32> = None;
        while let Some(candidate) = cursors
            .iter()
            .filter(|cursor| !cursor.is_exhausted())
            .map(TermCursor::doc_id)
            .min()
        {
            let threshold = top.threshold();
            if split_for != Some(threshold) {
                // Keep the largest bounds essential until the rest cannot
                // reach the threshold on their own.
                let mut nonessential_upper = total_upper;
                let mut count = 0;
                while count < cursors.len() && !below_threshold(nonessential_upper, threshold) {
                    nonessential_upper -= f64::from(cursors[count].upper_bound);
                    count += 1;
                }
                essential_count = count;
                split_for = Some(threshold);
            }
            let mut contributions: Vec<(usize, f32)> = cursors[..essential_count]
                .iter()
                .filter(|cursor| !cursor.is_exhausted() && cursor.doc_id() == candidate)
                .map(|cursor| (cursor.term_index, cursor.contribution()))
                .collect();
            let partial: f64 = contributions
                .iter()
                .map(|&(_, contribution)| f64::from(contribution))
                .sum();
            let nonessential_upper: f64 = cursors[essential_count..]
                .iter()
                .map(|cursor| f64::from(cursor.upper_bound))
                .sum();
            if below_threshold(partial + nonessential_upper, threshold) {
                advance_at(&mut cursors, candidate);
                continue;
            }
            contributions.extend(
                cursors[essential_count..]
                    .iter()
                    .filter(|cursor| !cursor.is_exhausted() && cursor.doc_id() == candidate)
                    .map(|cursor| (cursor.term_index, cursor.contribution())),
            );
            top.offer(candidate, canonical_score(contributions));
            stats.docs_scored += 1;
            advance_at(&mut cursors, candidate);
        }
        (top.into_sorted(), stats)
    }
}

/// Block-Max WAND retrieval.
///
/// The pivot logic of [`Wand`] plus a block-level bound: when the pivot is the
/// smallest current document, the contribution of every cursor at it is
/// bounded by the maximum of its current [`BLOCK_SIZE`]-posting block instead
/// of by the maximum of the whole posting list. When that tighter bound cannot
/// reach the threshold, the document is not scored: the cursors at it either
/// jump past the earliest block boundary or just drop the document.
#[derive(Debug, Clone, Copy)]
pub struct BlockMaxWand<'a> {
    index: &'a InMemoryIndex,
    params: Bm25Params,
}

impl<'a> BlockMaxWand<'a> {
    /// Creates a Block-Max WAND retriever.
    #[must_use]
    pub const fn new(index: &'a InMemoryIndex, params: Bm25Params) -> Self {
        Self { index, params }
    }

    /// Returns the same top-k as [`Bm25::search`].
    #[must_use]
    pub fn search(&self, query_terms: &[String], k: usize) -> Vec<ScoredDoc> {
        self.search_with_stats(query_terms, k).0
    }

    /// Like [`search`](Self::search), also returning the work counters.
    #[must_use]
    pub fn search_with_stats(
        &self,
        query_terms: &[String],
        k: usize,
    ) -> (Vec<ScoredDoc>, PruningStats) {
        let bm25 = Bm25::new(self.index, self.params);
        let mut cursors = term_cursors(&bm25, query_terms);
        let mut top = TopK::new(k);
        let mut stats = PruningStats::default();
        if k == 0 || cursors.is_empty() {
            return (top.into_sorted(), stats);
        }
        loop {
            // Exhausted cursors sort to the back.
            cursors.sort_unstable_by_key(|cursor| {
                if cursor.is_exhausted() {
                    u64::MAX
                } else {
                    u64::from(cursor.doc_id())
                }
            });
            let threshold = top.threshold();
            // Pivot selection is exactly WAND's: the first cursor whose prefix
            // of term upper bounds reaches the threshold.
            let mut accumulated = 0.0_f64;
            let mut pivot = None;
            for cursor in cursors.iter().filter(|cursor| !cursor.is_exhausted()) {
                accumulated += f64::from(cursor.upper_bound);
                if !below_threshold(accumulated, threshold) {
                    pivot = Some(cursor.doc_id());
                    break;
                }
            }
            let Some(pivot) = pivot else {
                break;
            };
            let first = cursors
                .iter()
                .find(|cursor| !cursor.is_exhausted())
                .map(TermCursor::doc_id);
            if first != Some(pivot) {
                for cursor in &mut cursors {
                    if !cursor.is_exhausted() && cursor.doc_id() < pivot {
                        cursor.advance_to(pivot);
                    }
                }
                continue;
            }
            // Every non-exhausted cursor is at or past the pivot now. For the
            // pivot document itself, only cursors at it can contribute: a
            // cursor past it does not contain it (posting lists are sorted).
            // Each contribution is bounded by the maximum of its current
            // block, which contains the pivot.
            let mut pivot_bound = 0.0_f64;
            let mut skip_bound = 0.0_f64;
            for cursor in cursors.iter().filter(|cursor| !cursor.is_exhausted()) {
                if cursor.doc_id() == pivot {
                    let block = f64::from(cursor.block_bound());
                    pivot_bound += block;
                    skip_bound += block;
                } else {
                    // A later cursor contributes nothing to the pivot, but it
                    // may contain documents skipped together with it, so the
                    // block jump is only safe against its term bound.
                    skip_bound += f64::from(cursor.upper_bound);
                }
            }
            if below_threshold(pivot_bound, threshold) {
                if below_threshold(skip_bound, threshold) {
                    // Jump every cursor at the pivot to just past the earliest
                    // block boundary among them: up to there, every skipped
                    // cursor is still inside the block whose maximum justified
                    // the jump.
                    let target = cursors
                        .iter()
                        .filter(|cursor| !cursor.is_exhausted() && cursor.doc_id() == pivot)
                        .map(TermCursor::block_end)
                        .min()
                        .map_or(pivot, |end| end.saturating_add(1));
                    for cursor in &mut cursors {
                        if !cursor.is_exhausted() && cursor.doc_id() == pivot {
                            if target > pivot {
                                cursor.advance_to(target);
                            } else {
                                // The block ends at u32::MAX: no doc id can
                                // jump past it, so drop just this document.
                                cursor.advance();
                            }
                        }
                    }
                } else {
                    // The document cannot enter the top-k, but the cursors
                    // cannot jump a range yet: drop just this document.
                    advance_at(&mut cursors, pivot);
                }
                continue;
            }
            let contributions = cursors
                .iter()
                .filter(|cursor| !cursor.is_exhausted() && cursor.doc_id() == pivot)
                .map(|cursor| (cursor.term_index, cursor.contribution()))
                .collect();
            top.offer(pivot, canonical_score(contributions));
            stats.docs_scored += 1;
            advance_at(&mut cursors, pivot);
        }
        (top.into_sorted(), stats)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{BlockMaxWand, MaxScore, Wand};
    use crate::bm25::{Bm25, Bm25Params, ScoredDoc};
    use crate::index::InMemoryIndex;

    const TOLERANCE: f32 = 1e-6;

    /// Deterministic linear congruential generator (Numerical Recipes
    /// constants), so every random case is reproducible from its seed.
    struct Lcg(u64);

    impl Lcg {
        const fn new(seed: u64) -> Self {
            Self(seed)
        }

        fn next_u32(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            // The high bits of an LCG have the longest period.
            u32::try_from(self.0 >> 32).unwrap_or(0)
        }

        fn below(&mut self, bound: usize) -> usize {
            if bound == 0 {
                0
            } else {
                usize::try_from(self.next_u32()).unwrap_or(0) % bound
            }
        }
    }

    /// Builds a random corpus of 50 to 500 documents over `vocab` terms with
    /// a Zipf-ish term distribution.
    fn random_corpus(rng: &mut Lcg, vocab: usize) -> InMemoryIndex {
        let doc_count = 50 + rng.below(451);
        let mut index = InMemoryIndex::new();
        for doc in 0..doc_count {
            let length = 5 + rng.below(36);
            let mut text = String::new();
            for token in 0..length {
                if token > 0 {
                    text.push(' ');
                }
                // Squaring a uniform rank skews it toward small ranks.
                let uniform = rng.below(vocab);
                let rank = uniform * uniform / vocab.max(1);
                text.push_str(&format!("t{rank}"));
            }
            index.add_document(u32::try_from(doc).unwrap_or(0), &text);
        }
        index
    }

    /// Random query of 1 to 8 term occurrences, repeats included.
    fn random_query(rng: &mut Lcg, vocab: usize) -> Vec<String> {
        let term_count = 1 + rng.below(8);
        (0..term_count)
            .map(|_| format!("t{}", rng.below(vocab)))
            .collect()
    }

    /// Number of distinct documents the exhaustive scorer would score.
    fn matching_docs(bm25: &Bm25<'_>, query: &[String]) -> usize {
        let mut docs = BTreeSet::new();
        for term in query {
            for (doc_id, _) in bm25.score_term(term) {
                docs.insert(doc_id);
            }
        }
        docs.len()
    }

    fn assert_same_top_k(actual: &[ScoredDoc], expected: &[ScoredDoc], context: &str) {
        assert_eq!(actual.len(), expected.len(), "{context}: result length");
        for (rank, (actual, expected)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(
                actual.doc_id, expected.doc_id,
                "{context}: document ID at rank {rank}"
            );
            assert!(
                (actual.score - expected.score).abs() <= TOLERANCE,
                "{context}: score at rank {rank}: expected {}, got {}",
                expected.score,
                actual.score
            );
        }
    }

    /// Queries in the fast differential run that every `cargo test` executes.
    const FAST_DIFFERENTIAL_QUERIES: usize = 5_000;
    /// Queries in the pre-registered correctness gate (`docs/checkpoints.md`:
    /// zero top-k mismatches vs exhaustive on 100,000 randomized queries).
    /// Run in release with
    /// `cargo test --release -p browspriv-engine -- --ignored`.
    const FULL_DIFFERENTIAL_QUERIES: usize = 100_000;
    /// Corpora built once per run and shared by every query. Rebuilding the
    /// corpus per query was the cost the old 200-case loop paid.
    const SHARED_CORPORA: usize = 8;

    /// First mismatch between `actual` and `expected`, if any.
    fn top_k_mismatch(actual: &[ScoredDoc], expected: &[ScoredDoc]) -> Option<String> {
        if actual.len() != expected.len() {
            return Some(format!(
                "result length {} != {}",
                actual.len(),
                expected.len()
            ));
        }
        for (rank, (actual, expected)) in actual.iter().zip(expected).enumerate() {
            if actual.doc_id != expected.doc_id {
                return Some(format!(
                    "rank {rank}: doc {} != {}",
                    actual.doc_id, expected.doc_id
                ));
            }
            if (actual.score - expected.score).abs() > TOLERANCE {
                return Some(format!(
                    "rank {rank}: score {} != {}",
                    actual.score, expected.score
                ));
            }
        }
        None
    }

    /// Runs `queries` randomized differential cases (WAND, `MaxScore` and
    /// Block-Max WAND against the exhaustive scorer) over the shared corpora
    /// and returns the documents each strategy scored in total.
    ///
    /// The corpora are built once from the LCG stream, so the per-query cost
    /// is retrieval, not corpus construction. Assertions are batched:
    /// mismatches are formatted only on failure and reported once, keeping the
    /// success path of the hot loop allocation-free.
    fn run_differential(queries: usize) -> [usize; 3] {
        let params = Bm25Params::default();
        let mut rng = Lcg::new(0x5EED_1234_ABCD);
        let corpora: Vec<(InMemoryIndex, usize)> = (0..SHARED_CORPORA)
            .map(|corpus| {
                let vocab = 8 + corpus * 6;
                (random_corpus(&mut rng, vocab), vocab)
            })
            .collect();
        let ks = [1, 5, 10, 50];
        let mut pruned = [false; 3];
        let mut totals = [0_usize; 3];
        let mut mismatch_count = 0_usize;
        let mut failures: Vec<String> = Vec::new();
        for case in 0..queries {
            let (index, vocab) = &corpora[rng.below(corpora.len())];
            let query = random_query(&mut rng, *vocab);
            let k = ks[rng.below(ks.len())];
            let bm25 = Bm25::new(index, params);
            let expected = bm25.search(&query, k);
            let exhaustive_docs = matching_docs(&bm25, &query);
            let outcomes = [
                (
                    "WAND",
                    Wand::new(index, params).search_with_stats(&query, k),
                ),
                (
                    "MaxScore",
                    MaxScore::new(index, params).search_with_stats(&query, k),
                ),
                (
                    "BlockMaxWand",
                    BlockMaxWand::new(index, params).search_with_stats(&query, k),
                ),
            ];
            for (strategy, (name, (results, stats))) in outcomes.into_iter().enumerate() {
                totals[strategy] += stats.docs_scored;
                pruned[strategy] |= stats.docs_scored < exhaustive_docs;
                let mismatch = top_k_mismatch(&results, &expected).or_else(|| {
                    (stats.docs_scored > exhaustive_docs).then(|| {
                        format!(
                            "scored {} documents, exhaustive scores {exhaustive_docs}",
                            stats.docs_scored
                        )
                    })
                });
                if let Some(mismatch) = mismatch {
                    mismatch_count += 1;
                    if failures.len() < 10 {
                        failures.push(format!(
                            "case {case} {name}: query {query:?}, k {k}: {mismatch}"
                        ));
                    }
                }
            }
        }
        assert_eq!(
            mismatch_count,
            0,
            "{mismatch_count} differential mismatches; first {}:\n{}",
            failures.len(),
            failures.join("\n")
        );
        assert!(pruned[0], "WAND never pruned across {queries} cases");
        assert!(pruned[1], "MaxScore never pruned across {queries} cases");
        assert!(
            pruned[2],
            "BlockMaxWand never pruned across {queries} cases"
        );
        // Block maxima never exceed a term's maximum, so BMW's bound is at
        // least as tight as WAND's and it must not score more documents.
        assert!(
            totals[2] <= totals[0],
            "BlockMaxWand scored {} documents, more than WAND's {} over {queries} cases",
            totals[2],
            totals[0]
        );
        eprintln!(
            "docs scored over {queries} random queries: WAND {}, MaxScore {}, BlockMaxWand {}",
            totals[0], totals[1], totals[2]
        );
        totals
    }

    #[test]
    fn random_cases_match_the_exhaustive_scorer() {
        run_differential(FAST_DIFFERENTIAL_QUERIES);
    }

    #[test]
    #[ignore = "pre-registered 100k-query gate; run in release: cargo test --release -p browspriv-engine -- --ignored"]
    fn hundred_thousand_queries_match_the_exhaustive_scorer() {
        run_differential(FULL_DIFFERENTIAL_QUERIES);
    }

    #[test]
    fn edge_cases_match_the_exhaustive_scorer() {
        let params = Bm25Params::default();
        let mut index = InMemoryIndex::new();
        index.add_document(3, "alpha beta beta");
        index.add_document(8, "beta gamma");
        let cases: Vec<(Vec<String>, usize)> = vec![
            (Vec::new(), 5),
            (vec!["alpha".into()], 0),
            (vec!["alpha".into()], 100),
            (vec!["missing".into()], 5),
            (vec!["missing".into(), "alpha".into()], 5),
            (vec!["alpha".into(), "alpha".into(), "beta".into()], 2),
            (vec!["beta".into()], 1),
        ];
        for (query, k) in cases {
            let bm25 = Bm25::new(&index, params);
            let wand = Wand::new(&index, params);
            let maxscore = MaxScore::new(&index, params);
            let bmw = BlockMaxWand::new(&index, params);
            let expected = bm25.search(&query, k);
            assert_same_top_k(
                &wand.search(&query, k),
                &expected,
                &format!("WAND edge query {query:?}, k {k}"),
            );
            assert_same_top_k(
                &maxscore.search(&query, k),
                &expected,
                &format!("MaxScore edge query {query:?}, k {k}"),
            );
            assert_same_top_k(
                &bmw.search(&query, k),
                &expected,
                &format!("BMW edge query {query:?}, k {k}"),
            );
        }
        // Empty index: every strategy returns nothing.
        let empty = InMemoryIndex::new();
        let query = vec!["alpha".to_owned()];
        assert!(Wand::new(&empty, params).search(&query, 5).is_empty());
        assert!(MaxScore::new(&empty, params).search(&query, 5).is_empty());
        assert!(
            BlockMaxWand::new(&empty, params)
                .search(&query, 5)
                .is_empty()
        );
    }

    #[test]
    fn pruning_skips_documents() {
        let mut index = InMemoryIndex::new();
        // Document 0 has the rare term and a high term frequency; the other
        // 49 documents only have the ubiquitous term.
        index.add_document(0, "common common common rare");
        for doc in 1..50 {
            index.add_document(doc, "common");
        }
        let params = Bm25Params::default();
        let bm25 = Bm25::new(&index, params);
        let query = vec!["common".to_owned(), "rare".to_owned()];
        let expected = bm25.search(&query, 1);
        assert_eq!(expected.len(), 1);
        assert_eq!(expected[0].doc_id, 0);
        let exhaustive_docs = matching_docs(&bm25, &query);
        assert_eq!(exhaustive_docs, 50);

        let (wand_results, wand_stats) = Wand::new(&index, params).search_with_stats(&query, 1);
        let (maxscore_results, maxscore_stats) =
            MaxScore::new(&index, params).search_with_stats(&query, 1);
        let (bmw_results, bmw_stats) =
            BlockMaxWand::new(&index, params).search_with_stats(&query, 1);
        assert_same_top_k(&wand_results, &expected, "WAND crafted case");
        assert_same_top_k(&maxscore_results, &expected, "MaxScore crafted case");
        assert_same_top_k(&bmw_results, &expected, "BMW crafted case");
        assert!(
            bmw_stats.docs_scored <= wand_stats.docs_scored,
            "BMW scored {} documents, WAND {}",
            bmw_stats.docs_scored,
            wand_stats.docs_scored
        );
        assert!(
            wand_stats.docs_scored < exhaustive_docs,
            "WAND scored {} of {exhaustive_docs} documents",
            wand_stats.docs_scored
        );
        assert!(
            maxscore_stats.docs_scored < exhaustive_docs,
            "MaxScore scored {} of {exhaustive_docs} documents",
            maxscore_stats.docs_scored
        );
    }

    #[test]
    fn repeated_terms_match_the_exhaustive_scorer() {
        let params = Bm25Params::default();
        let mut index = InMemoryIndex::new();
        index.add_document(0, "alpha alpha beta");
        index.add_document(1, "alpha beta beta");
        index.add_document(2, "beta");
        let bm25 = Bm25::new(&index, params);
        let query = vec!["alpha".to_owned(), "beta".to_owned(), "alpha".to_owned()];
        let expected = bm25.search(&query, 3);
        assert_same_top_k(
            &Wand::new(&index, params).search(&query, 3),
            &expected,
            "WAND repeats",
        );
        assert_same_top_k(
            &MaxScore::new(&index, params).search(&query, 3),
            &expected,
            "MaxScore repeats",
        );
        assert_same_top_k(
            &BlockMaxWand::new(&index, params).search(&query, 3),
            &expected,
            "BMW repeats",
        );
    }
}
