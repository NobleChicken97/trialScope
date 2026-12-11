//! The served BM25F retriever: Block-Max WAND over any [`PostingsSource`].
//!
//! This is the one retrieval path behind `/api/v1/search` and the search half
//! of `/api/v1/match`. It takes a [`QueryPlan`] (scored terms with their field
//! namespaces and weights, plus required/negated terms and phrases), runs a
//! document-at-a-time Block-Max WAND over the source's cursors, applies the
//! server's pre-filters through a closure, and emits per-field contributions
//! for the documents that enter the top-k.
//!
//! It replaces the server's private `Retriever`: planning, filters,
//! explanations, snippets, the cache and the swap stay in the server, while
//! the iteration and scoring live here and are shared with the in-memory
//! reference index through [`PostingsSource`]. Served and evaluated ranking
//! are therefore one scoring path with two sources.
//!
//! # Exactness under pruning
//!
//! The Block-Max WAND pivot accumulates each cursor's bound for its *current
//! block* and walks the block-end events that fall between cursor documents,
//! so a block whose maximum contribution cannot reach the k-th score is
//! skipped without scoring. A whole-list pass is the exactness fallback. The
//! skip uses the same block bounds. Both are true upper bounds (the cursor
//! contract), so a document is discarded only when it cannot reach the
//! current k-th score. Accepted documents are always scored exactly, in
//! query-term order, which is the order the exhaustive scorer accumulates
//! them in.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Instant;

use crate::bm25::Bm25Params;
use crate::source::{PostingsSource, SegmentedSource, SourceError, TermContribution, TermCursor};

/// Relative slack used when comparing an upper bound with the threshold.
const BOUND_SLACK: f64 = 1e-5;

/// One scored query term.
#[derive(Debug, Clone, PartialEq)]
pub struct TermQuery {
    /// Index-normalized term.
    pub term: String,
    /// Field ids the term may match.
    pub fields: Vec<u8>,
    /// Query weight (`1.0` for query terms, lower for concept expansions).
    pub weight: f32,
    /// Whether every result must contain the term.
    pub required: bool,
    /// Whether documents containing the term are excluded.
    pub negated: bool,
}

/// One quoted phrase clause with two or more terms.
#[derive(Debug, Clone, PartialEq)]
pub struct PhraseQuery {
    /// Index-normalized phrase terms, in order.
    pub terms: Vec<String>,
    /// Fields the phrase may match, in snippet-priority order (the first
    /// matching field is reported).
    pub fields: Vec<u8>,
    /// Whether documents containing the exact phrase are excluded.
    pub negated: bool,
}

/// A parsed and expanded query, ready for retrieval.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryPlan {
    /// Scored and constraint terms, in query order.
    pub terms: Vec<TermQuery>,
    /// Quoted phrases.
    pub phrases: Vec<PhraseQuery>,
}

/// Retrieval switches and per-request scoring context.
#[derive(Clone, Copy)]
pub struct RetrieverConfig<'a> {
    /// Number of documents to return.
    pub k: usize,
    /// BM25 parameters.
    pub params: Bm25Params,
    /// Field weights, indexed by field id.
    pub weights: &'a [f32],
    /// Field ids from best to worst snippet priority; the best field a
    /// document matched is reported. Empty means ascending field id.
    pub field_priority: &'a [u8],
    /// Extra pre-filter (attribute filters and record-derived metadata).
    /// Runs before the top-k offer, so the threshold only reflects documents
    /// that could be returned.
    ///
    /// `Sync` because [`retrieve_parallel`] shares one closure across the
    /// segment workers.
    pub accept: Option<&'a (dyn Fn(u32) -> bool + Sync)>,
    /// Whether to use block-level bounds (Block-Max WAND) or plain WAND.
    pub block_max: bool,
    /// A score that at least `k` documents reaching the same filters are known
    /// to have, used as the initial pruning threshold.
    ///
    /// [`retrieve_parallel`] fills it from the first completed segments, so a
    /// later segment starts from a global threshold instead of `-inf`. It must
    /// be a true statement about the source, or the top-k can come back short;
    /// `f32::NEG_INFINITY` means "no seed". BM25 scores are non-negative, so
    /// `0.0` is an equivalent no-op.
    pub threshold: f32,
}

/// One document that entered the top-k.
#[derive(Debug, Clone)]
pub struct RankedDocument {
    /// Document id.
    pub doc_id: u32,
    /// BM25F score summed over the plan's terms and phrases.
    pub score: f32,
    /// Per-field contributions, in query order.
    pub contributions: Vec<TermContribution>,
    /// Best (highest-priority) field the document matched.
    pub matched_field: Option<u8>,
}

/// Work counters and phase timings of one retrieval.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetrievalStats {
    /// Documents whose full score was computed.
    pub docs_scored: u64,
    /// Cursors built (distinct scored terms plus phrases).
    pub terms: u64,
    /// Phrase cursors built.
    pub phrases: u64,
    /// Postings decoded from the source.
    pub postings: u64,
    /// Posting blocks decoded.
    pub blocks: u64,
    /// Nanoseconds spent decoding posting blocks.
    pub decode_ns: u64,
    /// Nanoseconds spent building required/excluded sets and cursors.
    pub prepare_ns: u64,
    /// Nanoseconds spent in the pivot loop, explanations included.
    pub score_ns: u64,
    /// Nanoseconds of [`score_ns`](Self::score_ns) spent on explanations.
    pub explain_ns: u64,
    /// Document-frequency scan misses during this request.
    pub df_scans: u64,
    /// Document-frequency cache hits during this request.
    pub df_hits: u64,
}

/// A dense document bitset for required and excluded sets.
#[derive(Debug, Clone, Default)]
struct DocSet {
    words: Vec<u64>,
}

impl DocSet {
    /// An empty set covering `document_count` documents.
    fn new(document_count: u32) -> Self {
        Self {
            words: vec![0; usize::try_from(document_count).unwrap_or(0).div_ceil(64)],
        }
    }

    /// Sets `doc_id`.
    fn insert(&mut self, doc_id: u32) {
        let doc = doc_id as usize;
        if let Some(word) = self.words.get_mut(doc / 64) {
            *word |= 1 << (doc % 64);
        }
    }

    /// Whether `doc_id` is set.
    fn contains(&self, doc_id: u32) -> bool {
        let doc = doc_id as usize;
        self.words
            .get(doc / 64)
            .is_some_and(|word| word & (1 << (doc % 64)) != 0)
    }
}

/// One ranked entry: score with the exhaustive scorer's tie-break.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HitKey {
    score: f32,
    doc_id: u32,
}

impl Eq for HitKey {}

impl Ord for HitKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .total_cmp(&other.score)
            .then_with(|| other.doc_id.cmp(&self.doc_id))
    }
}

impl PartialOrd for HitKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Bounded best-first set of at most `k` hits with their explanation payload.
struct TopK {
    k: usize,
    heap: BinaryHeap<Reverse<HitKey>>,
    payloads: std::collections::HashMap<u32, (Vec<TermContribution>, Option<u8>)>,
}

impl TopK {
    fn new(k: usize) -> Self {
        Self {
            k,
            heap: BinaryHeap::with_capacity(k),
            payloads: std::collections::HashMap::new(),
        }
    }

    /// The k-th best score so far, or `-inf` while the set is not full.
    fn threshold(&self, seed: f32) -> f32 {
        let own = if self.k > 0 && self.heap.len() == self.k {
            self.heap
                .peek()
                .map_or(f32::NEG_INFINITY, |Reverse(key)| key.score)
        } else {
            f32::NEG_INFINITY
        };
        own.max(seed)
    }

    /// Whether `(score, doc_id)` would enter the set.
    fn would_accept(&self, doc_id: u32, score: f32) -> bool {
        if self.k == 0 {
            return false;
        }
        if self.heap.len() < self.k {
            return true;
        }
        self.heap
            .peek()
            .is_some_and(|Reverse(worst)| HitKey { score, doc_id } > *worst)
    }

    /// Offers a scored document and keeps its payload only when it enters.
    fn offer(
        &mut self,
        doc_id: u32,
        score: f32,
        entries: Vec<TermContribution>,
        field: Option<u8>,
    ) {
        if !self.would_accept(doc_id, score) {
            return;
        }
        if self.heap.len() == self.k
            && let Some(Reverse(evicted)) = self.heap.pop()
        {
            let _ = self.payloads.remove(&evicted.doc_id);
        }
        self.heap.push(Reverse(HitKey { score, doc_id }));
        let _ = self.payloads.insert(doc_id, (entries, field));
    }

    /// Drains the set best first: score descending, then document id ascending.
    fn into_sorted(self) -> Vec<RankedDocument> {
        let Self {
            heap, mut payloads, ..
        } = self;
        let mut hits: Vec<RankedDocument> = heap
            .into_iter()
            .map(|Reverse(key)| {
                let (contributions, matched_field) =
                    payloads.remove(&key.doc_id).unwrap_or_default();
                RankedDocument {
                    doc_id: key.doc_id,
                    score: key.score,
                    contributions,
                    matched_field,
                }
            })
            .collect();
        hits.sort_unstable_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.doc_id.cmp(&right.doc_id))
        });
        hits
    }
}

/// Whether `bound` is safely below `threshold`.
fn below_threshold(bound: f64, threshold: f32) -> bool {
    let slack = BOUND_SLACK * (1.0 + bound.abs());
    bound < f64::from(threshold) - slack
}

/// One scoring cursor with its query position.
struct ScoredCursor<C: TermCursor> {
    term_index: usize,
    cursor: C,
    upper_bound: f32,
    /// Last document covered by the cursor's current block bound.
    ///
    /// Cached so the pivot can read it without a trait call; refreshed from
    /// the cursor only when the cursor has moved past it (that is, into a new
    /// block).
    block_end: u32,
    /// Upper bound over the cursor's current block.
    block_bound: f32,
}

impl<C: TermCursor> ScoredCursor<C> {
    fn new(term_index: usize, cursor: C) -> Self {
        let upper_bound = cursor.upper_bound();
        let block_end = cursor.block_end();
        let block_bound = cursor.block_bound();
        Self {
            term_index,
            cursor,
            upper_bound,
            block_end,
            block_bound,
        }
    }

    /// Moves past the current document.
    fn advance(&mut self, current: u32) {
        self.cursor.advance();
        if current == self.block_end {
            self.refresh_block();
        }
    }

    /// Moves to the first posting at or after `target`.
    fn advance_to(&mut self, target: u32) {
        self.cursor.advance_to(target);
        if target > self.block_end {
            self.refresh_block();
        }
    }

    /// Refreshes the cached block bound after crossing a block boundary.
    fn refresh_block(&mut self) {
        if self.cursor.doc_id().is_some() {
            self.block_end = self.cursor.block_end();
            self.block_bound = self.cursor.block_bound();
        }
    }
}

/// Runs the plan over `source` and returns the best `k` documents.
///
/// # Errors
///
/// Returns [`SourceError`] when a posting block or the phrase positions cannot
/// be decoded.
#[allow(clippy::too_many_lines)] // One pivot loop is clearer than a split with eight parameters.
pub fn retrieve<S: PostingsSource>(
    source: &S,
    plan: &QueryPlan,
    config: &RetrieverConfig<'_>,
) -> Result<(Vec<RankedDocument>, RetrievalStats), SourceError> {
    let started = Instant::now();
    let mut stats = RetrievalStats::default();
    let df_before = source.df_statistics();
    let document_count = source.doc_count();

    // Required and excluded document sets. A phrase with no match contributes
    // an empty required set, which correctly makes the result empty.
    let mut required: Vec<DocSet> = Vec::new();
    let mut excluded = DocSet::new(document_count);

    for term in &plan.terms {
        if !term.required && !term.negated {
            continue;
        }
        let idf = crate::scoring::inverse_document_frequency(
            document_count,
            source.document_frequency(&term.term),
        );
        let fields: Vec<u8> = term
            .fields
            .iter()
            .copied()
            .filter(|&field| usize::from(field) < crate::source::FIELD_SLOTS)
            .collect();
        let Some(mut cursor) =
            source.bm25f_cursor(&term.term, &fields, 1.0, idf, config.params, config.weights)
        else {
            if term.required {
                required.push(DocSet::new(document_count));
            }
            continue;
        };
        let target = if term.negated {
            &mut excluded
        } else {
            required.push(DocSet::new(document_count));
            required
                .last_mut()
                .unwrap_or_else(|| unreachable!("just pushed"))
        };
        while let Some(doc_id) = cursor.doc_id() {
            target.insert(doc_id);
            cursor.advance();
        }
    }

    // Phrase sets and cursors. Each phrase is materialised once: the cursor
    // is both the scorer and the required set (a document without the phrase
    // is not at that cursor), so no second positions scan is needed.
    let mut phrase_cursors: Vec<ScoredCursor<S::Cursor<'_>>> = Vec::new();
    let mut required_phrases: Vec<usize> = Vec::new();
    for (phrase_index, phrase) in plan.phrases.iter().enumerate() {
        let idf_sum: f32 = phrase
            .terms
            .iter()
            .map(|term| {
                crate::scoring::inverse_document_frequency(
                    document_count,
                    source.document_frequency(term),
                )
            })
            .sum();
        let cursor = source.phrase_cursor(&phrase.terms, &phrase.fields, idf_sum)?;
        if phrase.negated {
            if let Some(mut cursor) = cursor {
                while let Some(doc_id) = cursor.doc_id() {
                    excluded.insert(doc_id);
                    cursor.advance();
                }
            }
            continue;
        }
        let Some(cursor) = cursor else {
            // No document contains the exact phrase: a required clause with no
            // matches makes the result empty.
            required.push(DocSet::new(document_count));
            continue;
        };
        let term_index = plan.terms.len() + phrase_index;
        stats.phrases += 1;
        required_phrases.push(term_index);
        phrase_cursors.push(ScoredCursor::new(term_index, cursor));
    }

    // Scoring cursors: distinct, non-negated terms with a posting.
    let mut cursors: Vec<ScoredCursor<S::Cursor<'_>>> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (term_index, term) in plan.terms.iter().enumerate() {
        if term.negated || !seen.insert(term.term.as_str()) {
            continue;
        }
        let idf = crate::scoring::inverse_document_frequency(
            document_count,
            source.document_frequency(&term.term),
        );
        if idf == 0.0 {
            continue;
        }
        let fields: Vec<u8> = term
            .fields
            .iter()
            .copied()
            .filter(|&field| usize::from(field) < crate::source::FIELD_SLOTS)
            .collect();
        let Some(cursor) = source.bm25f_cursor(
            &term.term,
            &fields,
            term.weight,
            idf,
            config.params,
            config.weights,
        ) else {
            continue;
        };
        stats.terms += 1;
        cursors.push(ScoredCursor::new(term_index, cursor));
    }
    cursors.append(&mut phrase_cursors);
    // Keep query order so scores accumulate exactly like the exhaustive
    // scorer (phrases follow the terms, as the server has always added them).
    cursors.sort_unstable_by_key(|cursor| cursor.term_index);

    let df_after = source.df_statistics();
    stats.df_scans = df_after.misses.saturating_sub(df_before.misses);
    stats.df_hits = df_after.hits.saturating_sub(df_before.hits);
    stats.prepare_ns = elapsed_ns(started);

    let loop_start = Instant::now();
    let mut top = TopK::new(config.k);
    let mut contributions: Vec<(usize, f32)> = Vec::with_capacity(cursors.len());
    let mut entries: Vec<TermContribution> = Vec::new();
    let mut matched: Vec<u8> = Vec::new();

    if config.k > 0 && !cursors.is_empty() {
        // The current document of every cursor, refreshed once per iteration.
        // Reading it through the trait on every comparison would dominate the
        // loop: a segment cursor resolves its document as the minimum over the
        // fields it holds, and a pivot iteration compares documents many times.
        let mut docs: Vec<u32> = vec![u32::MAX; cursors.len()];
        let mut order: Vec<usize> = Vec::with_capacity(cursors.len());
        loop {
            order.clear();
            for (index, cursor) in cursors.iter().enumerate() {
                docs[index] = cursor.cursor.doc_id().unwrap_or(u32::MAX);
                if docs[index] != u32::MAX {
                    order.push(index);
                }
            }
            order.sort_unstable_by_key(|&index| docs[index]);
            let threshold = top.threshold(config.threshold);
            let pivot = pivot(&cursors, &docs, &order, config.block_max, threshold);
            let Some(pivot) = pivot else {
                break;
            };
            let first = order.first().map(|&index| docs[index]);
            if first != Some(pivot) {
                for &index in &order {
                    if docs[index] < pivot {
                        cursors[index].advance_to(pivot);
                    }
                }
                continue;
            }
            if config.block_max && skip_block(&mut cursors, &docs, &order, pivot, threshold) {
                continue;
            }
            contributions.clear();
            let mut weighted = false;
            let mut at_pivot: Vec<usize> = Vec::with_capacity(cursors.len());
            for &index in &order {
                if docs[index] != pivot {
                    continue;
                }
                let (contribution, is_weighted) = cursors[index].cursor.contribution();
                weighted |= is_weighted;
                contributions.push((cursors[index].term_index, contribution));
                at_pivot.push(cursors[index].term_index);
            }
            contributions.sort_unstable_by_key(|&(term_index, _)| term_index);
            let score = contributions
                .iter()
                .fold(0.0_f32, |total, &(_, contribution)| total + contribution);
            stats.docs_scored += 1;

            let eligible = weighted
                && !excluded.contains(pivot)
                && required.iter().all(|set| set.contains(pivot))
                && required_phrases
                    .iter()
                    .all(|term_index| at_pivot.contains(term_index))
                && config.accept.is_none_or(|accept| accept(pivot));

            if eligible && top.would_accept(pivot, score) {
                let explain_start = Instant::now();
                entries.clear();
                matched.clear();
                let mut at: Vec<usize> = order
                    .iter()
                    .copied()
                    .filter(|&index| docs[index] == pivot)
                    .collect();
                at.sort_unstable_by_key(|&index| cursors[index].term_index);
                for index in at {
                    let cursor = &cursors[index];
                    cursor.cursor.explain(cursor.term_index, &mut entries);
                    cursor.cursor.matched_fields(&mut matched);
                }
                let field = best_field(&matched, config.field_priority);
                top.offer(pivot, score, entries.clone(), field);
                stats.explain_ns += elapsed_ns(explain_start);
            }

            for &index in &order {
                if docs[index] == pivot {
                    cursors[index].advance(docs[index]);
                }
            }
        }
    }
    stats.score_ns = elapsed_ns(loop_start);

    for cursor in &cursors {
        if let Some(error) = cursor.cursor.error() {
            return Err(SourceError::Decode(error.to_owned()));
        }
    }
    if let Some(error) = source.take_error() {
        return Err(SourceError::Decode(error));
    }
    for cursor in &cursors {
        let cursor_stats = cursor.cursor.stats();
        stats.postings += cursor_stats.postings;
        stats.blocks += cursor_stats.blocks;
        stats.decode_ns += cursor_stats.decode_ns;
    }
    Ok((top.into_sorted(), stats))
}

/// Adds `other`'s work counters to `stats`.
///
/// `terms` and `phrases` keep the maximum over the per-segment runs: each run
/// counts the query's cursors that exist in its own segment, so the largest
/// count is the closest single-run equivalent of "cursors built by the query".
/// The work counters (`docs_scored`, postings, blocks, nanoseconds) are summed,
/// because they measure work, not query shape.
fn accumulate_stats(stats: &mut RetrievalStats, other: &RetrievalStats) {
    stats.docs_scored += other.docs_scored;
    stats.terms = stats.terms.max(other.terms);
    stats.phrases = stats.phrases.max(other.phrases);
    stats.postings += other.postings;
    stats.blocks += other.blocks;
    stats.decode_ns += other.decode_ns;
    stats.prepare_ns = stats.prepare_ns.saturating_add(other.prepare_ns);
    stats.explain_ns += other.explain_ns;
    stats.df_scans += other.df_scans;
    stats.df_hits += other.df_hits;
}

/// Runs the plan over every segment of `source` concurrently, then merges the
/// per-segment top-k.
///
/// # Exactness
///
/// Segments hold contiguous, disjoint document ranges. A per-segment run with
/// the same `k` returns that segment's exact top-k, so a document outside its
/// segment's top-k has at least `k` strictly better documents in the same
/// segment. Those documents are better in the global order too, so the
/// document cannot enter the global top-k. The merge reuses [`TopK`], whose
/// order is `(score descending, document id ascending)`, so the output is
/// identical to [`retrieve`] over the whole source, ties included.
///
/// # Scheduling
///
/// Up to `workers` scoped OS threads pull segment indices from one atomic
/// counter, so uneven per-segment work does not leave a worker idle while a
/// fixed chunk is still running. Falls back to [`retrieve`] with one worker or
/// one segment. Plain `std::thread` is deliberate: the work is a fixed number
/// of coarse tasks per request, so a scoped thread per worker costs less than
/// adding a work-stealing runtime dependency, and the engine keeps no global
/// pool state.
///
/// # Shared pruning threshold
///
/// A per-segment run on its own starts from `-inf`, so it scores more documents
/// than one global run does: the local tenth-best score is below the global
/// one. Every segment whose top-k fills publishes its k-th score in an atomic;
/// the other workers use the highest published score as their initial
/// [`RetrieverConfig::threshold`]. That is exact (the score is reached by k
/// documents of the collection) and recovers most of the global pruning
/// without a serial pass. The first `workers` segments still start unseeded.
///
/// # Errors
///
/// Returns the first [`SourceError`] any segment reports.
pub fn retrieve_parallel<S: SegmentedSource>(
    source: &S,
    plan: &QueryPlan,
    config: &RetrieverConfig<'_>,
    workers: usize,
    seed_from_segments: bool,
) -> Result<(Vec<RankedDocument>, RetrievalStats), SourceError> {
    let segments = source.segment_count();
    let workers = workers.min(segments);
    if workers <= 1 {
        return retrieve(source, plan, config);
    }
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    // Shared pruning seed. BM25 scores are non-negative, so 0.0 means "none"
    // and the bit pattern orders like the number (`fetch_max` works). A worker
    // publishes the k-th score of every segment whose top-k it filled; any such
    // score is reached by k documents of the collection, so it is a valid
    // global threshold even though it came from one segment. WAND keeps the
    // higher of it and its own k-th score.
    let seed_bits = AtomicU32::new(0);
    // The A/B switch was asked for; keeping the atomic local makes the seed
    // path one branch per segment rather than a second driver.
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(
                    || -> Result<(Vec<RankedDocument>, RetrievalStats), SourceError> {
                        let mut top = TopK::new(config.k);
                        let mut stats = RetrievalStats::default();
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            if index >= segments {
                                break;
                            }
                            let seed = if seed_from_segments {
                                f32::from_bits(seed_bits.load(Ordering::Relaxed))
                            } else {
                                config.threshold
                            };
                            let mut segment_config = *config;
                            segment_config.threshold = config.threshold.max(seed);
                            let view = source.segment(index);
                            let (hits, segment_stats) = retrieve(&view, plan, &segment_config)?;
                            accumulate_stats(&mut stats, &segment_stats);
                            if seed_from_segments
                                && config.k > 0
                                && hits.len() == config.k
                                && let Some(last) = hits.last()
                            {
                                let _ =
                                    seed_bits.fetch_max(last.score.to_bits(), Ordering::Relaxed);
                            }
                            for hit in hits {
                                top.offer(
                                    hit.doc_id,
                                    hit.score,
                                    hit.contributions,
                                    hit.matched_field,
                                );
                            }
                        }
                        Ok((top.into_sorted(), stats))
                    },
                )
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle.join().unwrap_or_else(|_| {
                    Err(SourceError::Decode("segment worker panicked".to_owned()))
                })
            })
            .collect::<Vec<Result<(Vec<RankedDocument>, RetrievalStats), SourceError>>>()
    });

    let mut top = TopK::new(config.k);
    let mut stats = RetrievalStats::default();
    for result in results {
        let (hits, segment_stats) = result?;
        accumulate_stats(&mut stats, &segment_stats);
        for hit in hits {
            top.offer(hit.doc_id, hit.score, hit.contributions, hit.matched_field);
        }
    }
    // Wall time of the concurrent phase, like the single-source loop's
    // `score_ns`; the summed `decode_ns`/`prepare_ns` are CPU time.
    stats.score_ns = elapsed_ns(started);
    Ok((top.into_sorted(), stats))
}

/// The first document that can reach the threshold, or `None` when the
/// whole-list bounds prove that no remaining document can.
///
/// The Block-Max pass treats the score bound as a step function over document
/// ids. It changes only at a cursor's current document (the cursor enters the
/// prefix) and one past a cursor's block end (that cursor's contribution
/// switches from the tighter block bound to its whole-list bound). When the
/// current document's block bounds cannot reach the threshold, the pivot moves
/// to the next such event. Every document below that event has the same bound,
/// so they are all safe to skip; the next iteration re-evaluates with the
/// refreshed blocks. Sampling only the cursor documents would be unsafe: a
/// block can end at 156 while the next posting is at 159, and 159 may reach
/// the threshold even though no cursor is positioned there.
///
/// A pass with no event left is not proof that the list is exhausted: later
/// blocks may be larger. The whole-list pass is then run as the fallback, and
/// only its `None` stops the retrieval.
fn pivot<C: TermCursor>(
    cursors: &[ScoredCursor<C>],
    docs: &[u32],
    order: &[usize],
    block_max: bool,
    threshold: f32,
) -> Option<u32> {
    if block_max && let Some(candidate) = pivot_block_max(cursors, docs, order, threshold) {
        return Some(candidate);
    }
    pivot_upper(cursors, docs, order, threshold)
}

/// The Block-Max pivot: the first document whose accumulated block/whole-list
/// bound reaches the threshold, walking the block-end events that fall between
/// cursor documents.
fn pivot_block_max<C: TermCursor>(
    cursors: &[ScoredCursor<C>],
    docs: &[u32],
    order: &[usize],
    threshold: f32,
) -> Option<u32> {
    let first = *order.first().map(|&index| &docs[index])?;
    let mut accumulated = 0.0_f64;
    let mut position = 0;
    while position < order.len() && docs[order[position]] == first {
        let cursor = &cursors[order[position]];
        accumulated += if cursor.block_end >= first {
            f64::from(cursor.block_bound)
        } else {
            f64::from(cursor.upper_bound)
        };
        position += 1;
    }
    if !below_threshold(accumulated, threshold) {
        return Some(first);
    }

    // Sweep the remaining events in id order. A cursor's contribution switches
    // from its block bound to its whole-list bound at `block_end + 1`; a
    // cursor enters the prefix at its current document.
    let mut last_event = first;
    loop {
        let next_doc = order.get(position).map_or(u32::MAX, |&index| docs[index]);
        let mut event = u32::MAX;
        for &index in &order[..position] {
            let cursor = &cursors[index];
            if cursor.block_end == u32::MAX {
                continue;
            }
            let after = cursor.block_end.saturating_add(1);
            if after > last_event && after <= next_doc && after < event {
                event = after;
            }
        }
        if event != u32::MAX {
            for &index in &order[..position] {
                let cursor = &cursors[index];
                if cursor.block_end != u32::MAX && cursor.block_end.saturating_add(1) == event {
                    accumulated += f64::from(cursor.upper_bound) - f64::from(cursor.block_bound);
                }
            }
            last_event = event;
            if !below_threshold(accumulated, threshold) {
                return Some(event);
            }
            continue;
        }
        if position >= order.len() {
            return None;
        }
        while position < order.len() && docs[order[position]] == next_doc {
            let cursor = &cursors[order[position]];
            accumulated += if next_doc <= cursor.block_end {
                f64::from(cursor.block_bound)
            } else {
                f64::from(cursor.upper_bound)
            };
            position += 1;
        }
        if !below_threshold(accumulated, threshold) {
            return Some(next_doc);
        }
    }
}

/// Plain WAND: the first cursor (in document order) whose prefix of whole-list
/// bounds reaches the threshold.
fn pivot_upper<C: TermCursor>(
    cursors: &[ScoredCursor<C>],
    docs: &[u32],
    order: &[usize],
    threshold: f32,
) -> Option<u32> {
    let mut accumulated = 0.0_f64;
    for &index in order {
        accumulated += f64::from(cursors[index].upper_bound);
        if !below_threshold(accumulated, threshold) {
            return Some(docs[index]);
        }
    }
    None
}

/// Tries the Block-Max WAND skip at `pivot`.
///
/// Returns `true` when the pivot document was skipped (and every cursor at it
/// advanced). The skip is taken only when the block-level bound of the
/// cursors at the pivot is below the threshold *and* the bound over the whole
/// range those cursors may cover while keeping the same blocks is below it
/// too: cursors past the pivot contribute at most their term upper bound.
fn skip_block<C: TermCursor>(
    cursors: &mut [ScoredCursor<C>],
    docs: &[u32],
    order: &[usize],
    pivot: u32,
    threshold: f32,
) -> bool {
    let mut pivot_bound = 0.0_f64;
    let mut skip_bound = 0.0_f64;
    for &index in order {
        if docs[index] == pivot {
            let block = f64::from(cursors[index].block_bound);
            pivot_bound += block;
            skip_bound += block;
        } else {
            // A later cursor contributes nothing to the pivot, but it may
            // contain documents skipped together with it, so the block jump is
            // only safe against its term bound.
            skip_bound += f64::from(cursors[index].upper_bound);
        }
    }
    if !below_threshold(pivot_bound, threshold) {
        return false;
    }
    if below_threshold(skip_bound, threshold) {
        let target = order
            .iter()
            .filter(|&&index| docs[index] == pivot)
            .map(|&index| cursors[index].block_end)
            .min()
            .map_or(pivot, |end| end.saturating_add(1));
        for &index in order {
            if docs[index] == pivot {
                if target > pivot {
                    cursors[index].advance_to(target);
                } else {
                    // The block ends at u32::MAX: no doc id can jump past it,
                    // so drop just this document.
                    cursors[index].advance(docs[index]);
                }
            }
        }
    } else {
        // The document cannot enter the top-k, but the cursors cannot jump a
        // range yet: drop just this document.
        for &index in order {
            if docs[index] == pivot {
                cursors[index].advance(docs[index]);
            }
        }
    }
    true
}

/// The best field among `matched`, by `priority` order (ascending id when the
/// priority list is empty).
fn best_field(matched: &[u8], priority: &[u8]) -> Option<u8> {
    if priority.is_empty() {
        return matched.iter().copied().min();
    }
    priority
        .iter()
        .copied()
        .find(|field| matched.contains(field))
        .or_else(|| matched.iter().copied().min())
}

/// Nanoseconds of an elapsed instant, saturating.
fn elapsed_ns(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::{PhraseQuery, QueryPlan, RetrieverConfig, TermQuery, retrieve};
    use crate::bm25::Bm25Params;
    use crate::bm25f::Bm25f;
    use crate::index::InMemoryIndex;
    use crate::source::TermContribution;

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn corpus() -> InMemoryIndex {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(0, &[(0, "breast cancer trial"), (1, "breast cancer")]);
        index.add_document_fields(1, &[(0, "diabetes study"), (1, "breast")]);
        index.add_document_fields(2, &[(0, "asthma care"), (1, "cancer care")]);
        index
    }

    fn plan(words: &[&str]) -> QueryPlan {
        QueryPlan {
            terms: words
                .iter()
                .map(|term| TermQuery {
                    term: (*term).to_owned(),
                    fields: vec![0, 1],
                    weight: 1.0,
                    required: false,
                    negated: false,
                })
                .collect(),
            phrases: Vec::new(),
        }
    }

    fn config(weights: &[f32]) -> RetrieverConfig<'_> {
        RetrieverConfig {
            k: 10,
            params: Bm25Params::default(),
            weights,
            field_priority: &[0, 1],
            accept: None,
            block_max: true,
            threshold: f32::NEG_INFINITY,
        }
    }

    #[test]
    fn matches_the_exhaustive_bm25f_reference() {
        let index = corpus();
        let weights = [2.0, 1.0];
        let plan = plan(&["breast", "cancer"]);
        let (hits, _) = retrieve(&index, &plan, &config(&weights)).expect("retrieve");
        let reference = Bm25f::new(&index, Bm25Params::default(), weights.to_vec())
            .search(&terms(&["breast", "cancer"]), 10);
        assert_eq!(
            hits.iter().map(|hit| hit.doc_id).collect::<Vec<_>>(),
            reference.iter().map(|hit| hit.doc_id).collect::<Vec<_>>()
        );
        for (hit, expected) in hits.iter().zip(&reference) {
            assert!((hit.score - expected.score).abs() < 1e-5);
        }
    }

    #[test]
    fn explanations_sum_to_the_score() {
        let index = corpus();
        let weights = [2.0, 1.0];
        let (hits, stats) = retrieve(&index, &plan(&["breast"]), &config(&weights)).expect("run");
        assert!(stats.docs_scored > 0);
        for hit in &hits {
            let sum: f32 = hit
                .contributions
                .iter()
                .map(|entry| entry.contribution)
                .sum();
            assert!((sum - hit.score).abs() < 1e-5, "{sum} vs {}", hit.score);
            assert!(hit.matched_field.is_some());
        }
    }

    #[test]
    fn required_and_negated_terms_constrain_the_result() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let mut constrained = plan(&["breast", "diabetes"]);
        constrained.terms[1].required = true;
        let (hits, _) = retrieve(&index, &constrained, &config(&weights)).expect("run");
        assert_eq!(
            hits.iter().map(|hit| hit.doc_id).collect::<Vec<_>>(),
            vec![1]
        );

        let mut negative = plan(&["care"]);
        negative.terms[0].negated = true;
        let mut with_negative = plan(&["breast"]);
        with_negative.terms.push(negative.terms[0].clone());
        let (hits, _) = retrieve(&index, &with_negative, &config(&weights)).expect("run");
        assert!(hits.iter().all(|hit| hit.doc_id != 2));
    }

    #[test]
    fn phrases_are_required_and_scored() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let mut phrase_plan = plan(&[]);
        phrase_plan.phrases.push(PhraseQuery {
            terms: terms(&["breast", "cancer"]),
            fields: vec![0, 1],
            negated: false,
        });
        let (hits, stats) = retrieve(&index, &phrase_plan, &config(&weights)).expect("run");
        assert_eq!(stats.phrases, 1);
        assert_eq!(
            hits.iter().map(|hit| hit.doc_id).collect::<Vec<_>>(),
            vec![0]
        );
        let idf_sum: f32 = ["breast", "cancer"]
            .iter()
            .map(|term| {
                let doc_count = u32::try_from(index.doc_count()).expect("doc count");
                let df = u32::try_from(index.document_frequency(term)).expect("df");
                crate::scoring::inverse_document_frequency(doc_count, df)
            })
            .sum();
        assert!(
            (hits[0].score - 2.0 * idf_sum).abs() < 1e-5,
            "{}",
            hits[0].score
        );
    }

    #[test]
    fn a_missing_required_phrase_returns_nothing() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let mut phrase_plan = plan(&["breast"]);
        phrase_plan.phrases.push(PhraseQuery {
            terms: terms(&["cancer", "breast"]),
            fields: vec![0, 1],
            negated: false,
        });
        let (hits, _) = retrieve(&index, &phrase_plan, &config(&weights)).expect("run");
        assert!(hits.is_empty());
    }

    #[test]
    fn accept_filters_before_the_top_k() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let accept = |doc_id: u32| doc_id != 0;
        let mut filtered = config(&weights);
        filtered.accept = Some(&accept);
        let (hits, _) = retrieve(&index, &plan(&["breast"]), &filtered).expect("run");
        assert!(hits.iter().all(|hit| hit.doc_id != 0));
        let (plain, _) = retrieve(&index, &plan(&["breast"]), &config(&weights)).expect("run");
        assert_eq!(plain[0].doc_id, 0);
    }

    #[test]
    fn zero_k_and_empty_plans_return_nothing() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let mut zero = config(&weights);
        zero.k = 0;
        let (hits, _) = retrieve(&index, &plan(&["breast"]), &zero).expect("run");
        assert!(hits.is_empty());
        let (hits, _) = retrieve(&index, &QueryPlan::default(), &config(&weights)).expect("run");
        assert!(hits.is_empty());
    }

    #[test]
    fn term_weights_scale_the_score() {
        let index = corpus();
        let weights = [1.0, 1.0];
        let mut weighted = plan(&["breast"]);
        weighted.terms[0].weight = 0.5;
        let (half, _) = retrieve(&index, &weighted, &config(&weights)).expect("run");
        let (full, _) = retrieve(&index, &plan(&["breast"]), &config(&weights)).expect("run");
        assert!((half[0].score - 0.5 * full[0].score).abs() < 1e-5);
    }

    #[test]
    fn block_pivot_uses_block_bounds_and_falls_back_to_the_list_bound() {
        use super::{ScoredCursor, pivot, pivot_block_max, pivot_upper};
        use crate::source::{PostingsSource, TermCursor};

        // Two blocks: docs 0..128 carry one "alpha", docs 128..200 carry ten.
        let mut index = InMemoryIndex::new();
        for doc in 0..128_u32 {
            index.add_document_fields(doc, &[(0, "alpha")]);
        }
        for doc in 128..200_u32 {
            index.add_document_fields(
                doc,
                &[(
                    0,
                    "alpha alpha alpha alpha alpha alpha alpha alpha alpha alpha",
                )],
            );
        }
        let doc_count = u32::try_from(index.doc_count()).expect("doc count");
        let df = u32::try_from(index.document_frequency("alpha")).expect("df");
        let idf = crate::scoring::inverse_document_frequency(doc_count, df);
        let weights = [1.0_f32];
        let cursor = index
            .bm25f_cursor("alpha", &[0], 1.0, idf, Bm25Params::default(), &weights)
            .expect("cursor");
        let mut cursors = vec![ScoredCursor::new(0, cursor)];
        let first_block = cursors[0].block_bound;
        let list_bound = cursors[0].upper_bound;
        assert!(first_block < list_bound, "{first_block} vs {list_bound}");
        let threshold = f32::midpoint(first_block, list_bound);

        let docs = [cursors[0].cursor.doc_id().expect("first doc")];
        let order = [0_usize];
        // The first block cannot reach the threshold, so the block-aware pivot
        // names the first document after it and the whole block is skipped...
        assert_eq!(
            pivot_block_max(&cursors, &docs, &order, threshold),
            Some(128)
        );
        // ...whereas the whole-list bound already reaches it at document 0.
        assert_eq!(
            pivot_upper(&cursors, &docs, &order, threshold),
            Some(docs[0])
        );
        assert_eq!(pivot(&cursors, &docs, &order, true, threshold), Some(128));

        // The second block's bound reaches the threshold, so the block-aware
        // scan selects its first document.
        cursors[0].cursor.advance_to(128);
        cursors[0].refresh_block();
        let docs = [cursors[0].cursor.doc_id().expect("second block")];
        assert_eq!(docs[0], 128);
        assert_eq!(
            pivot_block_max(&cursors, &docs, &order, threshold),
            Some(128)
        );
    }

    /// A cursor with hand-set bounds, for pivot decisions only.
    struct MockCursor {
        document: Option<u32>,
        block_end: u32,
        block_bound: f32,
        upper_bound: f32,
    }

    impl crate::source::TermCursor for MockCursor {
        fn doc_id(&self) -> Option<u32> {
            self.document
        }

        fn advance(&mut self) {
            self.document = None;
        }

        fn advance_to(&mut self, target: u32) {
            if self.document.is_some_and(|doc| doc < target) {
                self.document = None;
            }
        }

        fn contribution(&self) -> (f32, bool) {
            (0.0, false)
        }

        fn upper_bound(&self) -> f32 {
            self.upper_bound
        }

        fn block_bound(&self) -> f32 {
            self.block_bound
        }

        fn block_end(&self) -> u32 {
            self.block_end
        }

        fn explain(&self, _term_index: usize, _entries: &mut Vec<TermContribution>) {}

        fn matched_fields(&self, _fields: &mut Vec<u8>) {}
    }

    #[test]
    fn block_pivot_samples_the_block_end_between_cursor_documents() {
        use super::{ScoredCursor, pivot};

        // Cursor 0 is at 153 and its block ends at 156; its *next* block may
        // reach 4.986. Cursor 1 is at 169 with a 5.9 block bound. The k-th
        // threshold is 4.863: document 157 is the first one that can reach it,
        // and a pivot that jumps straight to 169 would skip documents 157-168,
        // including one that scores above the threshold.
        let low = MockCursor {
            document: Some(153),
            block_end: 156,
            block_bound: 4.728,
            upper_bound: 4.986,
        };
        let high = MockCursor {
            document: Some(169),
            block_end: 169,
            block_bound: 5.901,
            upper_bound: 6.050,
        };
        let cursors = vec![ScoredCursor::new(0, low), ScoredCursor::new(1, high)];
        let docs = [153, 169];
        let order = [0_usize, 1];
        let threshold = 4.863;

        assert_eq!(pivot(&cursors, &docs, &order, true, threshold), Some(157));
        // Plain WAND sees cursor 0's whole-list bound at its current document.
        assert_eq!(pivot(&cursors, &docs, &order, false, threshold), Some(153));
    }
}
