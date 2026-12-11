//! A [`PostingsSource`] over memory-mapped segments, block at a time.
//!
//! [`SegmentIndex`] borrows the server's open [`SegmentReader`]s and the
//! per-document field lengths, so constructing one per request is a pointer
//! copy. It implements [`PostingsSource`] with a cursor that decodes one
//! 128-posting block of one field at a time and never materialises a posting
//! list. The served BM25F retriever
//! ([`crate::bm25f_retriever`]) is what runs over it.
//!
//! # Segments hold contiguous, ascending document ranges
//!
//! The builder requires dense, increasing document ids and flushes segments in
//! document order, so segment `s` covers `[starts[s], starts[s + 1])`. A
//! term's postings across segments are therefore globally sorted and disjoint:
//! a term cursor is "walk the current segment, then the next", with
//! whole-segment skips — not a k-way merge.
//!
//! # Block-Max WAND data
//!
//! The v3 format already stores, per 128-posting block of every field/term,
//! `first_doc_id`, `byte_offset`, `max_tf` and `min_doc_len`
//! ([`crate::postings::BlockMeta`]). [`SegmentIndex`] turns those raw
//! statistics into query-time bounds with the same formula BM25F scores with
//! ([`crate::scoring::block_contribution`]), so Block-Max WAND reads only the
//! blocks a top-k query actually visits. No format change is involved.
//!
//! # Exact global document frequency
//!
//! The dictionary stores per-field `doc_freq` only. IDF needs the union over
//! fields; summing the field counts overcounts any document containing the
//! term in several fields. [`SegmentIndex::document_frequency`] computes the
//! exact union in one streaming pass (document ids into a reusable bitset) and
//! caches it in the shared [`DfCache`]. [`SegmentIndex::prewarm`] runs the same
//! computation at startup for the highest-volume terms, so the first query
//! after a swap does not pay for the terms every query uses.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Mutex;
use std::time::Instant;

use crate::bm25::Bm25Params;
use crate::postings::BlockMeta;
use crate::scoring::block_contribution;
use crate::segment_reader::{SegmentReader, TermEntry};
use crate::source::{
    CursorStats, DfCache, PostingsSource, SegmentedSource, SourceError, TermContribution,
    TermCursor,
};

/// Number of scored fields of the registry schema.
///
/// Must equal `browspriv_indexer::fields::FIELD_COUNT`; the indexer asserts the
/// equality at compile time.
pub const FIELD_COUNT: usize = 8;

/// A borrowed index over the open segment readers.
///
/// The type is `Send + Sync` when the shared pieces are: the readers are
/// immutable, the field tables are borrowed, and the document-frequency cache
/// guards its map with a mutex.
pub struct SegmentIndex<'a> {
    /// Open segments in document order (every segment of the collection).
    segments: &'a [SegmentReader],
    /// Segment range this view produces cursors over.
    ///
    /// `0..segments.len()` for a full view. A scoped view restricts only the
    /// cursors; document counts, document frequencies and lengths stay
    /// collection-wide, so every cursor keeps the same global IDF and every
    /// document id stays valid. This is what lets one request run independent
    /// per-segment retrievals over the same statistics.
    scope: Range<usize>,
    /// `starts[s]` is the first document id of segment `s`; `starts[len]` is
    /// the collection's document count.
    starts: Vec<u32>,
    /// Per-document, per-field token lengths, indexed by document id.
    field_lengths: &'a [[u32; FIELD_COUNT]],
    /// Average token length per field.
    field_avgdl: &'a [f32; FIELD_COUNT],
    /// Exact global document frequencies, shared per index version.
    df_cache: &'a DfCache,
    /// Total number of tokens over every document and field.
    total_length: u64,
    /// First decode error met while computing a document frequency, reported
    /// through [`SegmentIndex::take_error`].
    error: Mutex<Option<String>>,
}

impl std::fmt::Debug for SegmentIndex<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SegmentIndex")
            .field("segments", &self.segments.len())
            .field("doc_count", &self.doc_count())
            .field("df_cache", &self.df_cache.stats())
            .finish_non_exhaustive()
    }
}

impl<'a> SegmentIndex<'a> {
    /// Builds the view, validating that the segments and the field tables
    /// describe the same collection.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::Decode`] when the segment document counts do not
    /// cover exactly the documents the length table has.
    pub fn new(
        segments: &'a [SegmentReader],
        field_lengths: &'a [[u32; FIELD_COUNT]],
        field_avgdl: &'a [f32; FIELD_COUNT],
        df_cache: &'a DfCache,
    ) -> Result<Self, SourceError> {
        // The v3 header stores the *cumulative* document count at flush time,
        // not the segment's own document count: document ids are dense over
        // the whole build, and segment `s` covers
        // `[segment[s-1].doc_count, segment[s].doc_count)`.
        let mut starts = Vec::with_capacity(segments.len() + 1);
        starts.push(0);
        for segment in segments {
            let end = segment.doc_count();
            if end < *starts.last().unwrap_or(&0) {
                return Err(SourceError::Decode(
                    "segment document counts are not cumulatively increasing".to_owned(),
                ));
            }
            starts.push(end);
        }
        let total = starts.last().copied().unwrap_or(0);
        let document_count = usize::try_from(total)
            .map_err(|_| SourceError::Decode("document count does not fit usize".to_owned()))?;
        if field_lengths.len() != document_count {
            return Err(SourceError::Decode(format!(
                "segments hold {document_count} documents, field lengths {}",
                field_lengths.len()
            )));
        }
        let total_length: u64 = field_lengths
            .iter()
            .map(|lengths| u64::from(lengths.iter().sum::<u32>()))
            .sum();
        Ok(Self {
            segments,
            scope: 0..segments.len(),
            starts,
            field_lengths,
            field_avgdl,
            df_cache,
            total_length,
            error: Mutex::new(None),
        })
    }

    /// A view whose cursors walk only `segments`.
    ///
    /// Document frequencies, document counts and lengths stay collection-wide:
    /// a scoped view is a shard of the same index, not a smaller collection.
    /// The caller must keep the range inside the segment slice.
    #[must_use]
    pub fn scoped(&self, segments: Range<usize>) -> Self {
        debug_assert!(segments.end <= self.segments.len() && segments.start <= segments.end);
        Self {
            segments: self.segments,
            scope: segments,
            starts: self.starts.clone(),
            field_lengths: self.field_lengths,
            field_avgdl: self.field_avgdl,
            df_cache: self.df_cache,
            total_length: self.total_length,
            error: Mutex::new(None),
        }
    }

    /// The segments the cursors of this view walk.
    fn cursor_segments(&self) -> &'a [SegmentReader] {
        self.segments.get(self.scope.clone()).unwrap_or_default()
    }

    /// The document-frequency cache this source reads and fills.
    #[must_use]
    pub const fn df_cache(&self) -> &DfCache {
        self.df_cache
    }

    /// Prewarms the document-frequency cache with the highest-volume terms.
    ///
    /// For each segment independently, the terms are ranked by their total
    /// posting volume in that segment (summed over fields) and the top
    /// `per_segment` are computed exactly. A term that ranks high in any
    /// segment is computed once; the cache skips it in the other segments.
    ///
    /// This is a startup cost, not a query cost: it also touches the posting
    /// pages of the terms every query is likely to use, so the first measured
    /// query does not pay their page faults.
    pub fn prewarm(&self, per_segment: usize) -> PrewarmStats {
        let mut stats = PrewarmStats::default();
        for segment in self.segments {
            // Volume per bare term within this segment (the key is
            // "{field}:{term}"; sorting by key groups a term's fields
            // together, so one pass accumulates without a random-access map).
            let mut volumes: HashMap<&str, u64> = HashMap::new();
            for entry in segment.terms() {
                let Some((_, term)) = entry.term.split_once(':') else {
                    continue;
                };
                *volumes.entry(term).or_insert(0) += u64::from(entry.doc_freq);
            }
            let mut ranked: Vec<(&str, u64)> = volumes.into_iter().collect();
            ranked.sort_unstable_by(|left, right| {
                right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0))
            });
            for (term, volume) in ranked.into_iter().take(per_segment) {
                if self.df_cache.get(term).is_some() {
                    continue;
                }
                let _ = self.document_frequency(term);
                stats.terms += 1;
                stats.postings += volume;
            }
        }
        stats
    }

    /// Number of segments in the view.
    #[must_use]
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// The first document-frequency decode error, clearing it.
    #[must_use]
    pub fn take_error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// Records a decode error for [`take_error`](Self::take_error).
    fn record_error(&self, message: String) {
        let mut slot = self
            .error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(message);
        }
    }

    /// Exact union document frequency, scanning the term's field lists.
    ///
    /// One pass over the postings of the term in every field and segment; the
    /// bitset is zeroed by the cache before this runs, so a reused buffer costs
    /// one `memset` per uncached term.
    fn compute_document_frequency(&self, term: &str, bitset: &mut Vec<u64>) -> u32 {
        let document_count = usize::try_from(self.doc_count()).unwrap_or(0);
        let words = document_count.div_ceil(64);
        if bitset.len() < words {
            bitset.resize(words, 0);
        }
        for field in 0..FIELD_COUNT {
            let key = format!("{field}:{term}");
            for segment in self.segments {
                match segment.posting_doc_ids(&key) {
                    Ok(doc_ids) => {
                        for doc_id in doc_ids {
                            let doc = doc_id as usize;
                            if let Some(word) = bitset.get_mut(doc / 64) {
                                *word |= 1 << (doc % 64);
                            }
                        }
                    }
                    Err(error) => self.record_error(format!("{error}")),
                }
            }
        }
        bitset[..words]
            .iter()
            .map(|word| word.count_ones())
            .sum::<u32>()
    }

    /// Cursor over one term in `fields`, or `None` when it has no posting in
    /// any of them.
    #[allow(clippy::too_many_arguments)] // The scoring context is flat by design.
    fn field_cursor(
        &self,
        term: &str,
        fields: &[u8],
        weight: f32,
        idf: f32,
        params: Bm25Params,
        weights: &[f32],
        combined: bool,
    ) -> Option<SegmentTermCursor<'_>> {
        if term.is_empty() {
            return None;
        }
        let mut cursors: Vec<FieldCursor<'_>> = Vec::with_capacity(fields.len());
        let combined_avgdl = self.average_document_length();
        for &field in fields {
            if usize::from(field) >= FIELD_COUNT {
                continue;
            }
            let field_weight = if combined {
                1.0
            } else {
                weights.get(usize::from(field)).copied().unwrap_or(0.0)
            };
            let avgdl = if combined {
                combined_avgdl
            } else {
                self.field_avgdl
                    .get(usize::from(field))
                    .copied()
                    .unwrap_or(0.0)
            };
            let key = format!("{field}:{term}");
            let mut cursor = FieldCursor::new(
                self.cursor_segments(),
                self.field_lengths,
                &self.error,
                key,
                field,
                field_weight,
                idf,
                params,
                weight,
                avgdl,
            );
            cursor.field_upper = cursor.global_upper_bound();
            cursor.load_first();
            if cursor.doc_id().is_some() {
                cursors.push(cursor);
            }
        }
        if cursors.is_empty() {
            return None;
        }
        let kind = if combined {
            SegmentCursorKind::Combined(cursors)
        } else {
            SegmentCursorKind::Fields(cursors)
        };
        let upper_bound = kind.upper_bound();
        Some(SegmentTermCursor {
            kind,
            idf,
            params,
            upper_bound,
        })
    }

    /// Phrase occurrences per document, field-local and in field priority
    /// order.
    fn phrase_occurrences(
        &self,
        terms: &[String],
        fields: &[u8],
    ) -> Result<Vec<PhraseOccurrence>, SourceError> {
        if terms.len() < 2 {
            return Ok(Vec::new());
        }
        let mut hits: BTreeMap<u32, PhraseOccurrence> = BTreeMap::new();
        for &field in fields {
            if usize::from(field) >= FIELD_COUNT {
                continue;
            }
            for segment in self.cursor_segments() {
                let mut lists: Vec<Vec<(u32, Vec<u32>)>> = Vec::with_capacity(terms.len());
                let mut missing = false;
                for term in terms {
                    let key = format!("{field}:{term}");
                    let postings = segment.postings_with_positions(&key)?;
                    if postings.is_empty() {
                        missing = true;
                        break;
                    }
                    lists.push(postings);
                }
                if missing {
                    continue;
                }
                let canonical: Vec<u32> = terms
                    .iter()
                    .map(|term| {
                        let first = terms
                            .iter()
                            .position(|candidate| candidate == term)
                            .unwrap_or(0);
                        u32::try_from(first).unwrap_or(u32::MAX)
                    })
                    .collect();
                let occurrences = intersect_phrases(&lists, &canonical);
                for (doc_id, count) in occurrences {
                    hits.entry(doc_id)
                        .and_modify(|hit| hit.occurrences += count)
                        .or_insert(PhraseOccurrence {
                            doc_id,
                            occurrences: count,
                            field,
                        });
                }
            }
        }
        Ok(hits.into_values().collect())
    }
}

/// Intersects per-term position lists of one field and segment, returning
/// `(doc_id, occurrences)` ascending.
///
/// The lists are sorted by document id. For each document present in every
/// list, the positions of all terms are interleaved in position order and
/// consecutive runs of `needle[0], needle[1], ...` are counted, where
/// `needle` maps each phrase term to the first phrase position that spells the
/// same term (so a repeated term compares equal to itself and overlapping
/// occurrences are counted, matching the engine's reference phrase
/// semantics).
fn intersect_phrases(lists: &[Vec<(u32, Vec<u32>)>], needle: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if lists.is_empty() || needle.len() < 2 {
        return out;
    }
    let mut positions = vec![0_usize; lists.len()];
    'docs: while positions[0] < lists[0].len() {
        let doc_id = lists[0][positions[0]].0;
        for (slot, list) in lists.iter().enumerate().skip(1) {
            while positions[slot] < list.len() && list[positions[slot]].0 < doc_id {
                positions[slot] += 1;
            }
            let Some(posting) = list.get(positions[slot]) else {
                break 'docs;
            };
            if posting.0 != doc_id {
                positions[0] += 1;
                continue 'docs;
            }
        }
        let mut interleaved: Vec<(u32, u32)> = Vec::new();
        for (slot, list) in lists.iter().enumerate() {
            if let Some((_, term_positions)) = list.get(positions[slot]) {
                let term = needle.get(slot).copied().unwrap_or(u32::MAX);
                interleaved.extend(term_positions.iter().map(|&position| (position, term)));
            }
        }
        interleaved.sort_unstable();
        interleaved.dedup_by_key(|entry| entry.0);
        let count = count_phrase_runs(&interleaved, needle);
        if count > 0 {
            out.push((doc_id, count));
        }
        positions[0] += 1;
    }
    out
}

/// Counts runs `(p, needle[0]), (p + 1, needle[1]), ...` in position order.
fn count_phrase_runs(interleaved: &[(u32, u32)], needle: &[u32]) -> u32 {
    let mut count = 0_u32;
    let term_count = needle.len();
    if term_count < 2 || interleaved.len() < term_count {
        return 0;
    }
    for (start, &(position, _)) in interleaved.iter().enumerate() {
        if start + term_count > interleaved.len() {
            break;
        }
        let complete = interleaved[start..start + term_count]
            .iter()
            .enumerate()
            .all(|(offset, &(at, term))| {
                at == position + u32::try_from(offset).unwrap_or(u32::MAX) && term == needle[offset]
            });
        if complete {
            count += 1;
        }
    }
    count
}

/// Statistics of a [`SegmentIndex::prewarm`] run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrewarmStats {
    /// Terms computed and cached.
    pub terms: u64,
    /// Postings visited while computing them.
    pub postings: u64,
}

/// One field's cursor over a term's blocks in a segment.
struct FieldCursor<'a> {
    /// The open segments, in document order.
    segments: &'a [SegmentReader],
    /// Per-document field lengths, indexed by document id.
    field_lengths: &'a [[u32; FIELD_COUNT]],
    /// First decode error of the source.
    errors: &'a Mutex<Option<String>>,
    /// Dictionary key (`"{field}:{term}"`).
    key: String,
    /// Field id reported in contributions.
    field: u8,
    /// Field weight from the ranking configuration.
    field_weight: f32,
    /// Term IDF.
    idf: f32,
    /// BM25 parameters.
    params: Bm25Params,
    /// Query weight (concept expansions are below `1.0`).
    phi: f32,
    /// Average length of `field`.
    avgdl: f32,
    /// Index of the current segment in [`SegmentIndex::segments`].
    segment: usize,
    /// Dictionary entry of the term in the current segment.
    entry: Option<&'a TermEntry>,
    /// Block metadata of the term in the current segment.
    blocks: &'a [BlockMeta],
    /// Encoded posting bytes of the term in the current segment.
    bytes: &'a [u8],
    /// Current block index.
    block: usize,
    /// Decoded postings of the current block.
    postings: Vec<(u32, u32)>,
    /// Current position in `postings`.
    position: usize,
    /// Last document id of the current block.
    block_end: u32,
    /// Block contribution bound.
    block_max: f32,
    /// Upper bound over the whole term in this field.
    field_upper: f32,
    /// First decode error.
    error: Option<String>,
    /// Decode counters.
    stats: CursorStats,
}

impl<'a> FieldCursor<'a> {
    /// Builds an empty cursor for `key` in `field`.
    #[allow(clippy::too_many_arguments)] // The scoring context is flat by design.
    fn new(
        segments: &'a [SegmentReader],
        field_lengths: &'a [[u32; FIELD_COUNT]],
        errors: &'a Mutex<Option<String>>,
        key: String,
        field: u8,
        field_weight: f32,
        idf: f32,
        params: Bm25Params,
        phi: f32,
        avgdl: f32,
    ) -> Self {
        Self {
            segments,
            field_lengths,
            errors,
            key,
            field,
            field_weight,
            idf,
            params,
            phi,
            avgdl,
            segment: 0,
            entry: None,
            blocks: &[],
            bytes: &[],
            block: 0,
            postings: Vec::new(),
            position: 0,
            block_end: 0,
            block_max: 0.0,
            field_upper: 0.0,
            error: None,
            stats: CursorStats::default(),
        }
    }

    /// Loads the first segment that contains the term and its first block.
    fn load_first(&mut self) {
        if !self.advance_segment() {
            return;
        }
        self.load_block(0);
    }

    /// Moves to the next segment that contains the term.
    ///
    /// Returns `false` when no later segment has it, leaving the cursor
    /// exhausted: the state of the last visited segment is cleared so a
    /// caller that jumped here can never read a stale posting.
    fn advance_segment(&mut self) -> bool {
        while self.segment < self.segments.len() {
            let reader = &self.segments[self.segment];
            if let Some(entry) = reader.term(&self.key) {
                self.entry = Some(entry);
                self.blocks = reader.blocks_for_term(&self.key);
                self.bytes = match reader.posting_slice(entry) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        self.record_error(format!("{error}"));
                        return false;
                    }
                };
                self.block = 0;
                self.position = 0;
                self.postings.clear();
                return true;
            }
            self.segment += 1;
        }
        self.segment = self.segments.len();
        self.entry = None;
        self.blocks = &[];
        self.bytes = &[];
        self.postings.clear();
        self.position = 0;
        self.block_end = u32::MAX;
        self.block_max = 0.0;
        false
    }

    /// Upper bound over the whole field list of every segment.
    ///
    /// The term's tightest statistics are spread across segments: one segment
    /// may hold the largest term frequency, another the shortest document. A
    /// bound computed from a single segment would not dominate the others, so
    /// this walks every segment's block metadata (no posting decode) once per
    /// cursor and the result stays fixed for the cursor's lifetime.
    fn global_upper_bound(&self) -> f32 {
        let mut max_tf = 0_u32;
        let mut min_len = 0_u32;
        for reader in self.segments {
            for block in reader.blocks_for_term(&self.key) {
                max_tf = max_tf.max(block.max_tf);
                if block.min_doc_len != 0 && (min_len == 0 || block.min_doc_len < min_len) {
                    min_len = block.min_doc_len;
                }
            }
        }
        if max_tf == 0 {
            return 0.0;
        }
        block_contribution(
            self.phi * self.field_weight,
            self.idf,
            max_tf,
            min_len,
            self.params.k1,
            self.params.b,
            self.avgdl,
        )
    }

    /// Decodes block `block` of the current segment.
    fn load_block(&mut self, block: usize) {
        self.block = block;
        self.position = 0;
        self.postings.clear();
        let Some(meta) = self.blocks.get(block) else {
            self.block_end = u32::MAX;
            self.block_max = 0.0;
            return;
        };
        let end = self
            .blocks
            .get(block + 1)
            .map_or(self.bytes.len(), |next| next.byte_offset);
        let Some(slice) = self.bytes.get(meta.byte_offset..end) else {
            self.record_error("posting block is outside the section".to_owned());
            return;
        };
        let started = Instant::now();
        let has_positions = self.entry.is_some_and(|entry| entry.has_positions);
        match crate::postings::decode_block(slice, meta.first_doc_id, has_positions) {
            Ok(postings) => {
                self.stats.decode_ns +=
                    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
                self.stats.blocks += 1;
                self.stats.postings += u64::try_from(postings.len()).unwrap_or(u64::MAX);
                self.block_end = postings
                    .last()
                    .map_or(meta.first_doc_id, |posting| posting.0);
                self.block_max = block_contribution(
                    self.phi * self.field_weight,
                    self.idf,
                    meta.max_tf,
                    meta.min_doc_len,
                    self.params.k1,
                    self.params.b,
                    self.avgdl,
                );
                self.postings = postings;
            }
            Err(error) => self.record_error(format!("{error}")),
        }
    }

    /// Moves to the next block, or the next segment when the block is last.
    fn next_block(&mut self) {
        if self.block + 1 < self.blocks.len() {
            self.load_block(self.block + 1);
            return;
        }
        self.segment += 1;
        if self.advance_segment() {
            self.load_block(0);
        }
    }

    /// Records a decode error on the index and the cursor.
    fn record_error(&mut self, message: String) {
        let mut slot = self
            .errors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(message.clone());
        }
        drop(slot);
        if self.error.is_none() {
            self.error = Some(message);
        }
        self.postings.clear();
        self.position = 0;
        self.block_end = u32::MAX;
        self.block_max = 0.0;
    }

    /// The current posting, or `None` when exhausted.
    fn posting(&self) -> Option<&(u32, u32)> {
        self.postings.get(self.position)
    }

    /// Token length of `doc` in this field.
    fn length(&self, doc: u32) -> u32 {
        self.field_lengths
            .get(doc as usize)
            .and_then(|lengths| lengths.get(usize::from(self.field)))
            .copied()
            .unwrap_or(0)
    }

    /// The current document id, or `None`.
    fn doc_id(&self) -> Option<u32> {
        self.posting().map(|posting| posting.0)
    }

    /// Moves past the current posting.
    fn advance(&mut self) {
        if self.position < self.postings.len() {
            self.position += 1;
        }
        if self.position >= self.postings.len() {
            self.next_block();
        }
    }

    /// Moves to the first posting with `doc_id >= target`.
    fn advance_to(&mut self, target: u32) {
        loop {
            let Some(doc) = self.doc_id() else {
                return;
            };
            if doc >= target {
                return;
            }
            if target <= self.block_end {
                self.position +=
                    self.postings[self.position..].partition_point(|posting| posting.0 < target);
                if self.position < self.postings.len() {
                    return;
                }
                self.next_block();
                continue;
            }
            // Skip whole blocks: the last block that starts at or before the
            // target may contain it; every earlier one cannot.
            let next = self
                .blocks
                .partition_point(|meta| meta.first_doc_id <= target)
                .saturating_sub(1);
            if next > self.block {
                self.load_block(next);
            } else {
                self.next_block();
            }
        }
    }

    /// Whether a posting exists at `doc`.
    fn at(&self, doc: u32) -> Option<&(u32, u32)> {
        self.posting().filter(|posting| posting.0 == doc)
    }
}

/// Cursor payload of a [`SegmentTermCursor`].
enum SegmentCursorKind<'a> {
    /// One field cursor per requested field, scored with BM25F.
    Fields(Vec<FieldCursor<'a>>),
    /// One cursor per field, summed into plain BM25 at each document.
    Combined(Vec<FieldCursor<'a>>),
    /// Materialised phrase occurrences.
    Phrase {
        /// Occurrences, ascending by document id.
        postings: Vec<PhraseOccurrence>,
        /// Current position.
        position: usize,
        /// Block maxima of `occurrences * idf_sum`.
        block_max: Vec<f32>,
    },
}

impl SegmentCursorKind<'_> {
    /// Upper bound over all fields (or over the phrase list).
    fn upper_bound(&self) -> f32 {
        match self {
            Self::Fields(fields) | Self::Combined(fields) => {
                fields.iter().map(|field| field.field_upper).sum()
            }
            Self::Phrase { block_max, .. } => block_max.iter().copied().fold(0.0_f32, f32::max),
        }
    }
}

/// One document's phrase occurrences in the best field.
#[derive(Debug, Clone, Copy)]
struct PhraseOccurrence {
    /// Document id.
    doc_id: u32,
    /// Number of consecutive occurrences in `field`.
    occurrences: u32,
    /// Highest-priority field the phrase occurred in.
    field: u8,
}

/// A [`TermCursor`] over [`SegmentIndex`]: one active block per field.
pub struct SegmentTermCursor<'a> {
    /// Field cursors or phrase occurrences.
    kind: SegmentCursorKind<'a>,
    /// Term IDF (summed IDF for a phrase).
    idf: f32,
    /// BM25 parameters.
    params: Bm25Params,
    /// Maximum contribution over the whole cursor.
    upper_bound: f32,
}

impl SegmentTermCursor<'_> {
    /// The field cursors, or an empty slice for a phrase.
    fn fields(&self) -> &[FieldCursor<'_>] {
        match &self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => fields,
            SegmentCursorKind::Phrase { .. } => &[],
        }
    }
}

impl TermCursor for SegmentTermCursor<'_> {
    fn doc_id(&self) -> Option<u32> {
        match &self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => {
                fields.iter().filter_map(FieldCursor::doc_id).min()
            }
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => postings.get(*position).map(|posting| posting.doc_id),
        }
    }

    fn advance(&mut self) {
        let Some(doc) = self.doc_id() else {
            return;
        };
        match &mut self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => {
                for field in fields {
                    if field.at(doc).is_some() {
                        field.advance();
                    }
                }
            }
            SegmentCursorKind::Phrase { position, .. } => *position += 1,
        }
    }

    fn advance_to(&mut self, target: u32) {
        match &mut self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => {
                for field in fields {
                    field.advance_to(target);
                }
            }
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => {
                let remaining = &postings[*position..];
                *position += remaining.partition_point(|posting| posting.doc_id < target);
            }
        }
    }

    fn contribution(&self) -> (f32, bool) {
        let Some(doc) = self.doc_id() else {
            return (0.0, false);
        };
        match &self.kind {
            SegmentCursorKind::Fields(fields) => {
                let mut total = 0.0_f32;
                let mut weighted = false;
                for field in fields {
                    let Some(&(_, tf)) = field.at(doc) else {
                        continue;
                    };
                    if field.field_weight > 0.0 {
                        weighted = true;
                    }
                    let length = field.length(doc);
                    total += crate::scoring::contribution(
                        field.phi * field.field_weight,
                        field.idf,
                        tf,
                        field.params.k1,
                        field.params.b,
                        length,
                        field.avgdl,
                    );
                }
                (total, weighted)
            }
            SegmentCursorKind::Combined(fields) => {
                let mut tf = 0_u32;
                let mut length = 0_u32;
                for field in fields {
                    if let Some(&(_, frequency)) = field.at(doc) {
                        tf = tf.saturating_add(frequency);
                        length = length.saturating_add(field.length(doc));
                    }
                }
                let average = fields.first().map_or(0.0, |field| field.avgdl);
                let idf = fields.first().map_or(0.0, |field| field.idf);
                if tf == 0 {
                    return (0.0, false);
                }
                (
                    crate::scoring::contribution(
                        1.0,
                        idf,
                        tf,
                        self.params.k1,
                        self.params.b,
                        length,
                        average,
                    ),
                    true,
                )
            }
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => {
                let Some(posting) = postings.get(*position) else {
                    return (0.0, false);
                };
                #[allow(clippy::cast_precision_loss)] // Counts stay far below 2^24.
                let occurrences = posting.occurrences as f32;
                (occurrences * self.idf, true)
            }
        }
    }

    fn upper_bound(&self) -> f32 {
        self.upper_bound
    }

    fn block_bound(&self) -> f32 {
        match &self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => {
                fields.iter().map(|field| field.block_max).sum()
            }
            SegmentCursorKind::Phrase {
                position,
                block_max,
                ..
            } => block_max
                .get(position / crate::postings::POSTINGS_PER_BLOCK)
                .copied()
                .unwrap_or(0.0),
        }
    }

    fn block_end(&self) -> u32 {
        match &self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => fields
                .iter()
                .filter(|field| field.doc_id().is_some())
                .map(|field| field.block_end)
                .min()
                .unwrap_or(u32::MAX),
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => {
                let block = position / crate::postings::POSTINGS_PER_BLOCK;
                let last = ((block + 1) * crate::postings::POSTINGS_PER_BLOCK).min(postings.len());
                postings
                    .get(last.saturating_sub(1))
                    .map_or(u32::MAX, |posting| posting.doc_id)
            }
        }
    }

    fn explain(&self, term_index: usize, entries: &mut Vec<TermContribution>) {
        let Some(doc) = self.doc_id() else {
            return;
        };
        match &self.kind {
            SegmentCursorKind::Fields(fields) => {
                for field in fields {
                    let Some(&(_, tf)) = field.at(doc) else {
                        continue;
                    };
                    if field.field_weight <= 0.0 {
                        continue;
                    }
                    let length = field.length(doc);
                    entries.push(TermContribution {
                        term_index,
                        field: field.field,
                        tf,
                        idf: field.idf,
                        contribution: crate::scoring::contribution(
                            field.phi * field.field_weight,
                            field.idf,
                            tf,
                            field.params.k1,
                            field.params.b,
                            length,
                            field.avgdl,
                        ),
                        weight: field.phi,
                    });
                }
            }
            SegmentCursorKind::Combined(fields) => {
                let mut tf = 0_u32;
                let mut length = 0_u32;
                for field in fields {
                    if let Some(&(_, frequency)) = field.at(doc) {
                        tf = tf.saturating_add(frequency);
                        length = length.saturating_add(field.length(doc));
                    }
                }
                if tf == 0 {
                    return;
                }
                let Some(first) = fields.first() else {
                    return;
                };
                entries.push(TermContribution {
                    term_index,
                    field: 0,
                    tf,
                    idf: first.idf,
                    contribution: crate::scoring::contribution(
                        1.0,
                        first.idf,
                        tf,
                        self.params.k1,
                        self.params.b,
                        length,
                        first.avgdl,
                    ),
                    weight: 1.0,
                });
            }
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => {
                if let Some(posting) = postings.get(*position) {
                    #[allow(clippy::cast_precision_loss)] // Counts stay far below 2^24.
                    let occurrences = posting.occurrences as f32;
                    entries.push(TermContribution {
                        term_index,
                        field: posting.field,
                        tf: posting.occurrences,
                        idf: self.idf,
                        contribution: occurrences * self.idf,
                        weight: 1.0,
                    });
                }
            }
        }
    }

    fn matched_fields(&self, fields_out: &mut Vec<u8>) {
        let Some(doc) = self.doc_id() else {
            return;
        };
        match &self.kind {
            SegmentCursorKind::Fields(fields) | SegmentCursorKind::Combined(fields) => {
                for field in fields {
                    if field.at(doc).is_some() {
                        fields_out.push(field.field);
                    }
                }
            }
            SegmentCursorKind::Phrase {
                postings, position, ..
            } => {
                if let Some(posting) = postings.get(*position) {
                    fields_out.push(posting.field);
                }
            }
        }
    }

    fn stats(&self) -> CursorStats {
        let mut stats = CursorStats::default();
        for field in self.fields() {
            stats.postings += field.stats.postings;
            stats.blocks += field.stats.blocks;
            stats.decode_ns += field.stats.decode_ns;
        }
        stats
    }

    fn error(&self) -> Option<&str> {
        self.fields()
            .iter()
            .find_map(|field| field.error.as_deref())
    }
}

impl PostingsSource for SegmentIndex<'_> {
    type Cursor<'a>
        = SegmentTermCursor<'a>
    where
        Self: 'a;

    fn doc_count(&self) -> u32 {
        self.starts.last().copied().unwrap_or(0)
    }

    fn document_frequency(&self, term: &str) -> u32 {
        self.df_cache
            .get_or_compute(term, |bitset| self.compute_document_frequency(term, bitset))
    }

    fn document_length(&self, doc_id: u32) -> u32 {
        self.field_lengths
            .get(doc_id as usize)
            .map_or(0, |lengths| lengths.iter().sum())
    }

    fn average_document_length(&self) -> f32 {
        let documents = u64::from(self.doc_count());
        if documents == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)] // Token totals stay far below 2^24.
        let average = self.total_length as f32 / documents as f32;
        average
    }

    fn field_length(&self, field: u8, doc_id: u32) -> u32 {
        self.field_lengths
            .get(doc_id as usize)
            .and_then(|lengths| lengths.get(usize::from(field)))
            .copied()
            .unwrap_or(0)
    }

    fn average_field_length(&self, field: u8) -> f32 {
        self.field_avgdl
            .get(usize::from(field))
            .copied()
            .unwrap_or(0.0)
    }

    fn bm25_cursor(
        &self,
        term: &str,
        idf: f32,
        params: Bm25Params,
    ) -> Option<SegmentTermCursor<'_>> {
        let fields: Vec<u8> = (0..FIELD_COUNT)
            .filter_map(|field| u8::try_from(field).ok())
            .collect();
        self.field_cursor(term, &fields, 1.0, idf, params, &[], true)
    }

    fn bm25f_cursor(
        &self,
        term: &str,
        fields: &[u8],
        weight: f32,
        idf: f32,
        params: Bm25Params,
        weights: &[f32],
    ) -> Option<SegmentTermCursor<'_>> {
        self.field_cursor(term, fields, weight, idf, params, weights, false)
    }

    fn phrase_cursor(
        &self,
        terms: &[String],
        fields: &[u8],
        idf_sum: f32,
    ) -> Result<Option<SegmentTermCursor<'_>>, SourceError> {
        let occurrences = self.phrase_occurrences(terms, fields)?;
        if occurrences.is_empty() {
            return Ok(None);
        }
        let mut block_max = Vec::with_capacity(
            occurrences
                .len()
                .div_ceil(crate::postings::POSTINGS_PER_BLOCK),
        );
        for block in occurrences.chunks(crate::postings::POSTINGS_PER_BLOCK) {
            let mut maximum = 0.0_f32;
            for posting in block {
                #[allow(clippy::cast_precision_loss)] // Counts stay far below 2^24.
                let count = posting.occurrences as f32;
                maximum = maximum.max(count * idf_sum);
            }
            block_max.push(maximum);
        }
        let upper_bound = block_max.iter().copied().fold(0.0_f32, f32::max);
        Ok(Some(SegmentTermCursor {
            kind: SegmentCursorKind::Phrase {
                postings: occurrences,
                position: 0,
                block_max,
            },
            idf: idf_sum,
            params: Bm25Params::default(),
            upper_bound,
        }))
    }

    fn df_statistics(&self) -> crate::source::DfCacheStats {
        self.df_cache.stats()
    }

    fn take_error(&self) -> Option<String> {
        SegmentIndex::take_error(self)
    }
}

impl SegmentedSource for SegmentIndex<'_> {
    fn segment_count(&self) -> usize {
        self.scope.len()
    }

    fn segment(&self, index: usize) -> Self {
        let start = self.scope.start + index;
        self.scoped(start..start + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::{FIELD_COUNT, SegmentIndex, count_phrase_runs, intersect_phrases};
    use crate::source::{DfCache, PostingsSource};

    #[test]
    fn phrase_runs_count_overlapping_occurrences() {
        // "a a a" for the phrase "a a": two overlapping occurrences.
        let interleaved = vec![(0, 0), (1, 0), (2, 0)];
        assert_eq!(count_phrase_runs(&interleaved, &[0, 0]), 2);
        // "a b a b" for "a b": two occurrences, at 0 and at 2.
        let interleaved = vec![(0, 0), (1, 1), (2, 0), (3, 1)];
        assert_eq!(count_phrase_runs(&interleaved, &[0, 1]), 2);
        // A gap breaks the run.
        let interleaved = vec![(0, 0), (2, 1)];
        assert_eq!(count_phrase_runs(&interleaved, &[0, 1]), 0);
        // Longer phrase, right order only.
        let interleaved = vec![(0, 0), (1, 2), (2, 1)];
        assert_eq!(count_phrase_runs(&interleaved, &[0, 1, 2]), 0);
        let interleaved = vec![(0, 0), (1, 1), (2, 2)];
        assert_eq!(count_phrase_runs(&interleaved, &[0, 1, 2]), 1);
    }

    #[test]
    fn intersect_phrases_matches_per_document_position_lists() {
        let lists = vec![
            vec![(1, vec![0, 3]), (4, vec![7])],
            vec![(1, vec![1]), (2, vec![0]), (4, vec![8])],
        ];
        assert_eq!(intersect_phrases(&lists, &[0, 1]), vec![(1, 1), (4, 1)]);
        let lists = vec![vec![(1, vec![0])], vec![(1, vec![2])]];
        assert_eq!(intersect_phrases(&lists, &[0, 1]), Vec::new());
        // The phrase "a a" repeats a term: both lists hold the same positions.
        let lists = vec![vec![(1, vec![0, 1, 2])], vec![(1, vec![0, 1, 2])]];
        assert_eq!(intersect_phrases(&lists, &[0, 0]), vec![(1, 2)]);
    }

    #[test]
    fn field_count_matches_the_indexer() {
        assert_eq!(FIELD_COUNT, browspriv_indexer::fields::FIELD_COUNT);
    }

    #[test]
    fn empty_index_is_well_formed() {
        let cache = DfCache::default();
        let index = SegmentIndex::new(&[], &[], &[0.0; FIELD_COUNT], &cache).expect("empty");
        assert_eq!(index.doc_count(), 0);
        assert_eq!(PostingsSource::document_frequency(&index, "term"), 0);
    }
}
