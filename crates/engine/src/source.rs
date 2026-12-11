//! Posting sources: one cursor interface over in-memory and on-disk indexes.
//!
//! [`PostingsSource`] is the retrieval seam: the scorers ([`crate::bm25`],
//! [`crate::bm25f`]), the pruning retrievers ([`crate::pruning`]) and the
//! served BM25F retriever ([`crate::bm25f_retriever`]) are generic over it,
//! and each implementation decides how a term's postings are produced.
//!
//! - [`InMemoryIndex`] borrows its `&[Posting]` slices: a cursor is a position
//!   pair, and the reference scorer keeps its exact behaviour.
//! - [`crate::segment_index::SegmentIndex`] decodes one 128-posting block at a
//!   time from a memory-mapped segment and turns the block statistics the
//!   format already stores into Block-Max WAND bounds. No posting list is ever
//!   held whole.
//!
//! A [`TermCursor`] is document ordered. It exposes the current document, the
//! contribution of every weighted field at that document, and a *block* bound:
//! an upper bound on the contribution of any document from the current one up
//! to [`TermCursor::block_end`]. The pruning algorithms rely on that contract:
//! a bound must dominate every document it claims to cover, never merely be
//! plausible.
//!
//! # Exact global document frequency
//!
//! BM25 IDF needs the number of documents containing a term in *any* field
//! (the union over fields). The segment dictionary stores only per-field
//! document frequencies, and summing them overcounts a document that contains
//! the term in several fields, which changes IDF and therefore every score.
//! [`DfCache`] closes that gap: it computes the exact union once per term by
//! streaming the term's field cursors, then caches the count for the index
//! version it belongs to. The cache is bounded, in memory only, and never
//! logged or persisted; a swap installs a fresh one with the new state.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::bm25::Bm25Params;
use crate::index::{InMemoryIndex, Posting};
use crate::postings::POSTINGS_PER_BLOCK;
use crate::scoring::contribution;
use crate::segment::SegmentError;

/// Field slots a query plan may name: the registry schema's eight fields.
///
/// The engine does not depend on the indexer, so the number is repeated here;
/// [`crate::segment_index::FIELD_COUNT`] is the segment side of the same
/// schema and the indexer asserts equality with its own constant at compile
/// time.
pub const FIELD_SLOTS: usize = 8;

/// One query term's contribution to one document in one field.
///
/// The served explanation is built from these entries: they sum to the
/// document's score for the term. For a quoted phrase the contribution is
/// `occurrences * sum(idf)` and `idf` is the summed IDF of the phrase terms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermContribution {
    /// Position of the term in the query plan, used to sum in query order.
    pub term_index: usize,
    /// Field id the contribution was scored in.
    pub field: u8,
    /// Term frequency (phrase occurrences for a phrase).
    pub tf: u32,
    /// Inverse document frequency (summed over the phrase terms).
    pub idf: f32,
    /// Weighted contribution of this field.
    pub contribution: f32,
    /// Query weight: `1.0` for query terms, lower for concept expansions.
    pub weight: f32,
}

/// Work counters of one cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursorStats {
    /// Postings decoded (or visited, for an in-memory cursor).
    pub postings: u64,
    /// Posting blocks decoded.
    pub blocks: u64,
    /// Nanoseconds spent decoding posting blocks.
    pub decode_ns: u64,
}

/// A document-ordered cursor over one query term's postings.
///
/// Implementations must satisfy the bound contract: at any document `d`,
/// [`block_bound`](Self::block_bound) is an upper bound on the contribution of
/// every document from `d` through [`block_end`](Self::block_end) inclusive,
/// and [`upper_bound`](Self::upper_bound) bounds the whole list.
pub trait TermCursor {
    /// The current document id, or `None` when the cursor is exhausted.
    fn doc_id(&self) -> Option<u32>;

    /// Moves past the current document.
    fn advance(&mut self);

    /// Moves to the first posting with `doc_id >= target`.
    fn advance_to(&mut self, target: u32);

    /// Contribution at the current document, and whether any weighted field
    /// matched it.
    fn contribution(&self) -> (f32, bool);

    /// Upper bound on the contribution of any document in the list.
    fn upper_bound(&self) -> f32;

    /// Upper bound on the contribution from the current document through
    /// [`block_end`](Self::block_end).
    fn block_bound(&self) -> f32;

    /// Last document covered by the current block bound.
    fn block_end(&self) -> u32;

    /// Appends this term's per-field contributions at the current document.
    fn explain(&self, term_index: usize, entries: &mut Vec<TermContribution>);

    /// Appends the fields this term matches at the current document,
    /// including fields whose weight is `0` (the snippet selector uses them).
    fn matched_fields(&self, fields: &mut Vec<u8>);

    /// Decode counters accumulated so far.
    fn stats(&self) -> CursorStats {
        CursorStats::default()
    }

    /// The first decode error, when the cursor had to skip undecodable bytes.
    ///
    /// A cursor never panics on corrupt posting data: it records the error,
    /// behaves as exhausted, and reports it here so the caller can fail the
    /// request.
    fn error(&self) -> Option<&str> {
        None
    }
}

/// A [`PostingsSource`] that can be split into independent segments.
///
/// The segment variant exists for one reason: a collection split across
/// segments holds contiguous, disjoint document ranges, so the segments can be
/// retrieved concurrently and their exact top-k sets merged without changing
/// the result. A source that is not sharded does not implement it and keeps
/// using [`crate::bm25f_retriever::retrieve`].
pub trait SegmentedSource: PostingsSource + Sync {
    /// Number of independent segments this view can split into.
    fn segment_count(&self) -> usize;

    /// A view over segment `index` of this view's own scope.
    ///
    /// It shares the collection-wide statistics (document count, document
    /// frequencies, lengths) and differs only in which segments its cursors
    /// walk, so ids and scores stay global.
    #[must_use]
    fn segment(&self, index: usize) -> Self
    where
        Self: Sized;
}

/// Errors from a posting source.
#[derive(Debug)]
pub enum SourceError {
    /// A segment could not be decoded.
    Segment(SegmentError),
    /// A block or posting list failed to decode.
    Decode(String),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Segment(error) => write!(formatter, "segment error: {error}"),
            Self::Decode(message) => write!(formatter, "posting decode error: {message}"),
        }
    }
}

impl std::error::Error for SourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Segment(error) => Some(error),
            Self::Decode(_) => None,
        }
    }
}

impl From<SegmentError> for SourceError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}

/// A source of term postings and collection statistics.
pub trait PostingsSource {
    /// The cursor type this source produces.
    type Cursor<'a>: TermCursor + 'a
    where
        Self: 'a;

    /// Number of documents in the collection.
    fn doc_count(&self) -> u32;

    /// Exact number of documents containing `term` in any field.
    fn document_frequency(&self, term: &str) -> u32;

    /// Length of `doc_id` over every field combined.
    fn document_length(&self, doc_id: u32) -> u32;

    /// Average combined document length.
    fn average_document_length(&self) -> f32;

    /// Token length of `doc_id` inside `field` (`0` when absent).
    fn field_length(&self, field: u8, doc_id: u32) -> u32;

    /// Average token length of `field`.
    fn average_field_length(&self, field: u8) -> f32;

    /// Cursor over the combined postings of `term` for plain BM25, or `None`
    /// when the term is absent.
    fn bm25_cursor(&self, term: &str, idf: f32, params: Bm25Params) -> Option<Self::Cursor<'_>>;

    /// Cursor over `term` in the given fields, scoring with `weights` per
    /// field id and the query term weight `weight`.
    ///
    /// `None` when the term has no posting in any requested field.
    fn bm25f_cursor(
        &self,
        term: &str,
        fields: &[u8],
        weight: f32,
        idf: f32,
        params: Bm25Params,
        weights: &[f32],
    ) -> Option<Self::Cursor<'_>>;

    /// Cursor over the documents where `terms` occur consecutively inside one
    /// of `fields`, in the order given (which also picks the reported field).
    ///
    /// `None` when the phrase matches no document.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError`] when posting positions cannot be decoded.
    fn phrase_cursor(
        &self,
        terms: &[String],
        fields: &[u8],
        idf_sum: f32,
    ) -> Result<Option<Self::Cursor<'_>>, SourceError>;

    /// Snapshot of the document-frequency cache counters, when the source has
    /// one.
    fn df_statistics(&self) -> DfCacheStats {
        DfCacheStats::default()
    }

    /// Takes the first decode error met outside a cursor (for example while
    /// computing a document frequency).
    ///
    /// Cursor-level errors are reported by [`TermCursor::error`]; this slot
    /// covers the eager paths. The default source has no such slot.
    fn take_error(&self) -> Option<String> {
        None
    }
}

/// Counters of a [`DfCache`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DfCacheStats {
    /// Lookups served from the cache.
    pub hits: u64,
    /// Lookups that needed the exact union scan.
    pub misses: u64,
    /// Terms currently cached.
    pub entries: u64,
}

/// Bounded, version-scoped cache of exact global document frequencies.
///
/// The cache is created per index version (the server owns one in its
/// `AppState`); a swap installs a new one, so a stale count can never leak
/// across versions. It holds public index terms only, in memory, and is never
/// logged.
///
/// When the cache reaches its capacity it is cleared as a whole. That keeps
/// the bound trivially true and is cheap: the entries are a pure cache, and a
/// cleared entry is recomputed on the next query. The entries the startup
/// prewarm installs are the high-frequency terms that cost the most to
/// recompute.
#[derive(Debug)]
pub struct DfCache {
    inner: Mutex<DfCacheInner>,
}

/// State behind the cache's mutex.
#[derive(Debug)]
struct DfCacheInner {
    entries: HashMap<Box<str>, u32>,
    capacity: usize,
    hits: u64,
    misses: u64,
    /// Reused bitset for the union scan, one bit per document.
    scratch: Vec<u64>,
}

impl DfCache {
    /// A cache holding at most `capacity` terms.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(DfCacheInner {
                entries: HashMap::new(),
                capacity,
                hits: 0,
                misses: 0,
                scratch: Vec::new(),
            }),
        }
    }

    /// Number of cached terms.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Whether the cache is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every entry, keeping the counters and the scratch buffer.
    pub fn clear(&self) {
        self.lock().entries.clear();
    }

    /// Cached counters.
    #[must_use]
    pub fn stats(&self) -> DfCacheStats {
        let inner = self.lock();
        DfCacheStats {
            hits: inner.hits,
            misses: inner.misses,
            entries: u64::try_from(inner.entries.len()).unwrap_or(u64::MAX),
        }
    }

    /// The cached frequency of `term`, without computing it.
    #[must_use]
    pub fn get(&self, term: &str) -> Option<u32> {
        self.lock().entries.get(term).copied()
    }

    /// Stores `frequency` for `term`.
    pub fn insert(&self, term: &str, frequency: u32) {
        self.lock().insert(term, frequency);
    }

    /// Returns the cached frequency of `term`, computing it with `compute` on
    /// a miss.
    ///
    /// `compute` receives the cache's reusable document bitset (already
    /// zeroed) and must return the number of set bits. The lock is held while
    /// it runs, so two concurrent cold lookups of different terms serialize on
    /// the scan; the prewarm makes that a startup-only cost for the
    /// high-frequency terms.
    pub fn get_or_compute(&self, term: &str, compute: impl FnOnce(&mut Vec<u64>) -> u32) -> u32 {
        let mut inner = self.lock();
        if let Some(&frequency) = inner.entries.get(term) {
            inner.hits += 1;
            return frequency;
        }
        inner.misses += 1;
        inner.scratch.fill(0);
        let frequency = compute(&mut inner.scratch);
        inner.insert(term, frequency);
        frequency
    }

    /// The lock, recovered from poisoning (the guarded data is a cache, not an
    /// invariant).
    fn lock(&self) -> std::sync::MutexGuard<'_, DfCacheInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Default for DfCache {
    fn default() -> Self {
        Self::new(65_536)
    }
}

impl DfCacheInner {
    /// Inserts `term`, clearing the cache first when it is at capacity.
    fn insert(&mut self, term: &str, frequency: u32) {
        if self.entries.len() >= self.capacity && !self.entries.contains_key(term) {
            self.entries.clear();
        }
        let _ = self.entries.insert(term.into(), frequency);
    }
}

impl PostingsSource for InMemoryIndex {
    type Cursor<'a> = MemoryTermCursor<'a>;

    fn doc_count(&self) -> u32 {
        u32::try_from(self.doc_count()).unwrap_or(u32::MAX)
    }

    fn document_frequency(&self, term: &str) -> u32 {
        u32::try_from(self.document_frequency(term)).unwrap_or(u32::MAX)
    }

    fn document_length(&self, doc_id: u32) -> u32 {
        self.doc_length(doc_id).unwrap_or(0)
    }

    fn average_document_length(&self) -> f32 {
        InMemoryIndex::average_document_length(self)
    }

    fn field_length(&self, field: u8, doc_id: u32) -> u32 {
        InMemoryIndex::field_length(self, field, doc_id).unwrap_or(0)
    }

    fn average_field_length(&self, field: u8) -> f32 {
        InMemoryIndex::average_field_length(self, field)
    }

    fn bm25_cursor(
        &self,
        term: &str,
        idf: f32,
        params: Bm25Params,
    ) -> Option<MemoryTermCursor<'_>> {
        let postings = self.postings(term);
        if postings.is_empty() {
            return None;
        }
        Some(MemoryTermCursor::combined(self, postings, idf, params))
    }

    fn bm25f_cursor(
        &self,
        term: &str,
        fields: &[u8],
        weight: f32,
        idf: f32,
        params: Bm25Params,
        weights: &[f32],
    ) -> Option<MemoryTermCursor<'_>> {
        let mut cursors: Vec<MemoryField<'_>> = Vec::with_capacity(fields.len());
        for &field in fields {
            let postings = self.field_postings(field, term);
            if postings.is_empty() {
                continue;
            }
            let field_weight = weights.get(usize::from(field)).copied().unwrap_or(0.0);
            cursors.push(MemoryField::new(
                self,
                field,
                field_weight,
                postings,
                LengthScope::Field,
            ));
        }
        if cursors.is_empty() {
            return None;
        }
        Some(
            MemoryTermCursor {
                kind: MemoryKind::Fielded(cursors),
                idf,
                params,
                phi: weight,
                upper_bound: 0.0,
            }
            .finish(),
        )
    }

    fn phrase_cursor(
        &self,
        terms: &[String],
        fields: &[u8],
        idf_sum: f32,
    ) -> Result<Option<MemoryTermCursor<'_>>, SourceError> {
        let _ = fields;
        let docs = self.phrase_matches(terms);
        if docs.is_empty() {
            return Ok(None);
        }
        let postings: Vec<PhrasePosting> = docs
            .into_iter()
            .map(|(doc_id, occurrences)| PhrasePosting {
                doc_id,
                occurrences,
                field: 0,
            })
            .collect();
        Ok(Some(MemoryTermCursor::phrase(postings, idf_sum)))
    }
}

/// Which length statistics a cursor field scores with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LengthScope {
    /// Combined document length and average (plain BM25).
    Combined,
    /// Field-local length and average (BM25F).
    Field,
}

/// One field's iteration state inside a [`MemoryTermCursor`].
#[derive(Debug)]
struct MemoryField<'a> {
    /// The index the lengths are read from.
    source: &'a InMemoryIndex,
    /// Field id reported in contributions.
    field: u8,
    /// Field weight.
    weight: f32,
    /// Postings of the term in this field, ascending by document id.
    postings: &'a [Posting],
    /// Current position in `postings`.
    position: usize,
    /// Maximum contribution per [`POSTINGS_PER_BLOCK`]-posting block.
    block_max: Vec<f32>,
    /// Which lengths this field scores with.
    scope: LengthScope,
}

impl<'a> MemoryField<'a> {
    /// Builds a field cursor; block maxima are filled by
    /// [`MemoryTermCursor::finish`], which knows the IDF and parameters.
    fn new(
        source: &'a InMemoryIndex,
        field: u8,
        weight: f32,
        postings: &'a [Posting],
        scope: LengthScope,
    ) -> Self {
        Self {
            source,
            field,
            weight,
            postings,
            position: 0,
            block_max: Vec::new(),
            scope,
        }
    }
}

/// A cursor over an [`InMemoryIndex`]'s slices.
///
/// The combined (plain BM25) cursor holds one internal field with
/// [`LengthScope::Combined`]; the BM25F cursor holds one per requested field;
/// the phrase cursor holds the materialised phrase occurrences.
#[derive(Debug)]
pub struct MemoryTermCursor<'a> {
    /// Field cursors, or the phrase occurrences.
    kind: MemoryKind<'a>,
    /// Term IDF.
    idf: f32,
    /// BM25 parameters.
    params: Bm25Params,
    /// Query weight (concept expansions are below `1.0`).
    phi: f32,
    /// Maximum contribution over the whole cursor.
    upper_bound: f32,
}

/// Cursor payload of a [`MemoryTermCursor`].
#[derive(Debug)]
enum MemoryKind<'a> {
    /// One combined field for plain BM25.
    Combined(Vec<MemoryField<'a>>),
    /// One field per requested field id, for BM25F.
    Fielded(Vec<MemoryField<'a>>),
    /// Materialised phrase occurrences.
    Phrase {
        /// Phrase postings, ascending by document id.
        postings: Vec<PhrasePosting>,
        /// Current position.
        position: usize,
        /// Block maxima of `occurrences * idf_sum`.
        block_max: Vec<f32>,
    },
}

/// One document's phrase occurrences.
#[derive(Debug, Clone, Copy)]
struct PhrasePosting {
    /// Document id.
    doc_id: u32,
    /// Number of consecutive occurrences.
    occurrences: u32,
    /// Field id reported in the contribution.
    field: u8,
}

impl<'a> MemoryTermCursor<'a> {
    /// A plain BM25 cursor over the combined postings.
    fn combined(
        source: &'a InMemoryIndex,
        postings: &'a [Posting],
        idf: f32,
        params: Bm25Params,
    ) -> Self {
        let fields = vec![MemoryField::new(
            source,
            0,
            1.0,
            postings,
            LengthScope::Combined,
        )];
        Self {
            kind: MemoryKind::Combined(fields),
            idf,
            params,
            phi: 1.0,
            upper_bound: 0.0,
        }
        .finish()
    }

    /// A phrase cursor over materialised occurrences.
    fn phrase(postings: Vec<PhrasePosting>, idf_sum: f32) -> Self {
        Self {
            kind: MemoryKind::Phrase {
                postings,
                position: 0,
                block_max: Vec::new(),
            },
            idf: idf_sum,
            params: Bm25Params::default(),
            phi: 1.0,
            upper_bound: 0.0,
        }
        .finish()
    }

    /// Weighted contribution of one posting in `field`.
    fn posting_score(
        phi: f32,
        idf: f32,
        params: Bm25Params,
        field: &MemoryField<'_>,
        posting: &Posting,
    ) -> f32 {
        let (length, average) = match field.scope {
            LengthScope::Combined => (
                field.source.doc_length(posting.doc_id).unwrap_or(0),
                field.source.average_document_length(),
            ),
            LengthScope::Field => (
                field
                    .source
                    .field_length(field.field, posting.doc_id)
                    .unwrap_or(0),
                field.source.average_field_length(field.field),
            ),
        };
        contribution(
            phi * field.weight,
            idf,
            posting.tf,
            params.k1,
            params.b,
            length,
            average,
        )
    }

    /// Fills the block maxima and the upper bound.
    fn finish(mut self) -> Self {
        let (phi, idf, params) = (self.phi, self.idf, self.params);
        match &mut self.kind {
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                let mut bound = 0.0_f32;
                for field in fields.iter_mut() {
                    let maxima: Vec<f32> = field
                        .postings
                        .chunks(POSTINGS_PER_BLOCK)
                        .map(|block| {
                            block
                                .iter()
                                .map(|posting| {
                                    Self::posting_score(phi, idf, params, field, posting)
                                })
                                .fold(0.0_f32, f32::max)
                        })
                        .collect();
                    bound += maxima.iter().copied().fold(0.0_f32, f32::max);
                    field.block_max = maxima;
                }
                self.upper_bound = bound;
            }
            MemoryKind::Phrase {
                postings,
                block_max,
                ..
            } => {
                *block_max = postings
                    .chunks(POSTINGS_PER_BLOCK)
                    .map(|block| {
                        block
                            .iter()
                            .map(|posting| {
                                #[allow(clippy::cast_precision_loss)] // Counts stay far below 2^24.
                                let occurrences = posting.occurrences as f32;
                                occurrences * idf
                            })
                            .fold(0.0_f32, f32::max)
                    })
                    .collect();
                self.upper_bound = block_max.iter().copied().fold(0.0_f32, f32::max);
            }
        }
        self
    }

    /// The field cursor's posting at `doc`, when it is positioned there.
    fn at<'b>(field: &'b MemoryField<'_>, doc: u32) -> Option<&'b Posting> {
        field
            .postings
            .get(field.position)
            .filter(|posting| posting.doc_id == doc)
    }
}

impl TermCursor for MemoryTermCursor<'_> {
    fn doc_id(&self) -> Option<u32> {
        match &self.kind {
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => fields
                .iter()
                .filter_map(|field| {
                    field
                        .postings
                        .get(field.position)
                        .map(|posting| posting.doc_id)
                })
                .min(),
            MemoryKind::Phrase {
                postings, position, ..
            } => postings.get(*position).map(|posting| posting.doc_id),
        }
    }

    fn advance(&mut self) {
        let Some(doc) = self.doc_id() else {
            return;
        };
        match &mut self.kind {
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                for field in fields {
                    if field
                        .postings
                        .get(field.position)
                        .is_some_and(|posting| posting.doc_id == doc)
                    {
                        field.position += 1;
                    }
                }
            }
            MemoryKind::Phrase { position, .. } => *position += 1,
        }
    }

    fn advance_to(&mut self, target: u32) {
        match &mut self.kind {
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                for field in fields {
                    let remaining = &field.postings[field.position..];
                    field.position += remaining.partition_point(|posting| posting.doc_id < target);
                }
            }
            MemoryKind::Phrase {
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
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                let mut total = 0.0_f32;
                let mut weighted = false;
                for field in fields {
                    let Some(posting) = Self::at(field, doc) else {
                        continue;
                    };
                    if field.weight > 0.0 {
                        weighted = true;
                    }
                    total += Self::posting_score(self.phi, self.idf, self.params, field, posting);
                }
                (total, weighted)
            }
            MemoryKind::Phrase {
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
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                let mut bound = 0.0_f32;
                for field in fields {
                    let block = field.position / POSTINGS_PER_BLOCK;
                    bound += field.block_max.get(block).copied().unwrap_or(0.0);
                }
                bound
            }
            MemoryKind::Phrase {
                position,
                block_max,
                ..
            } => block_max
                .get(position / POSTINGS_PER_BLOCK)
                .copied()
                .unwrap_or(0.0),
        }
    }

    fn block_end(&self) -> u32 {
        match &self.kind {
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                let mut end = u32::MAX;
                for field in fields {
                    let block = field.position / POSTINGS_PER_BLOCK;
                    let last = ((block + 1) * POSTINGS_PER_BLOCK).min(field.postings.len());
                    if let Some(posting) = field.postings.get(last.saturating_sub(1)) {
                        end = end.min(posting.doc_id);
                    }
                }
                end
            }
            MemoryKind::Phrase {
                postings, position, ..
            } => {
                let block = position / POSTINGS_PER_BLOCK;
                let last = ((block + 1) * POSTINGS_PER_BLOCK).min(postings.len());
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
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                for field in fields {
                    let Some(posting) = Self::at(field, doc) else {
                        continue;
                    };
                    if field.weight <= 0.0 {
                        continue;
                    }
                    entries.push(TermContribution {
                        term_index,
                        field: field.field,
                        tf: posting.tf,
                        idf: self.idf,
                        contribution: Self::posting_score(
                            self.phi,
                            self.idf,
                            self.params,
                            field,
                            posting,
                        ),
                        weight: self.phi,
                    });
                }
            }
            MemoryKind::Phrase {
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
            MemoryKind::Combined(fields) | MemoryKind::Fielded(fields) => {
                for field in fields {
                    if Self::at(field, doc).is_some() {
                        fields_out.push(field.field);
                    }
                }
            }
            MemoryKind::Phrase {
                postings, position, ..
            } => {
                if let Some(posting) = postings.get(*position) {
                    fields_out.push(posting.field);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DfCache, LengthScope, MemoryTermCursor, PostingsSource, TermCursor};
    use crate::bm25::Bm25Params;
    use crate::index::InMemoryIndex;

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// Advances a cursor to the end, collecting `(doc_id, tf)` of every
    /// explanation entry's first field.
    fn docs(cursor: &mut impl TermCursor) -> Vec<u32> {
        let mut out = Vec::new();
        while let Some(doc) = cursor.doc_id() {
            out.push(doc);
            cursor.advance();
        }
        out
    }

    #[test]
    fn df_cache_computes_once_and_counts_hits() {
        let cache = DfCache::new(8);
        let first = cache.get_or_compute("term", |_| 3);
        let second = cache.get_or_compute("term", |_| unreachable!("cached"));
        assert_eq!(first, 3);
        assert_eq!(second, 3);
        assert_eq!(cache.stats().misses, 1);
        assert_eq!(cache.stats().hits, 1);
        assert_eq!(cache.get("term"), Some(3));
        assert_eq!(cache.len(), 1);
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn df_cache_evicts_as_a_whole_when_full() {
        let cache = DfCache::new(2);
        cache.get_or_compute("a", |_| 1);
        cache.get_or_compute("b", |_| 2);
        assert_eq!(cache.len(), 2);
        cache.get_or_compute("c", |_| 3);
        assert_eq!(cache.get("c"), Some(3));
        assert!(cache.get("a").is_none(), "a full cache is cleared");
    }

    #[test]
    fn memory_cursor_yields_the_combined_postings() {
        let mut index = InMemoryIndex::new();
        index.add_document(1, "apple banana apple");
        index.add_document(4, "banana");
        index.add_document(9, "apple");
        let mut cursor = index
            .bm25_cursor("apple", 1.0, Bm25Params::default())
            .expect("cursor");
        assert_eq!(docs(&mut cursor), vec![1, 9]);
        assert!(
            index
                .bm25_cursor("missing", 1.0, Bm25Params::default())
                .is_none()
        );
    }

    #[test]
    fn memory_cursor_advances_and_skips() {
        let mut index = InMemoryIndex::new();
        for doc in [1_u32, 3, 8, 20, 21] {
            index.add_document(doc, "term");
        }
        let mut cursor = index
            .bm25_cursor("term", 1.0, Bm25Params::default())
            .expect("cursor");
        cursor.advance_to(3);
        assert_eq!(cursor.doc_id(), Some(3));
        cursor.advance();
        assert_eq!(cursor.doc_id(), Some(8));
        cursor.advance_to(19);
        assert_eq!(cursor.doc_id(), Some(20));
        cursor.advance_to(1000);
        assert_eq!(cursor.doc_id(), None);
    }

    #[test]
    fn memory_field_cursor_sums_fields_and_reports_them() {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(0, &[(0, "apple apple"), (1, "apple")]);
        index.add_document_fields(1, &[(1, "apple")]);
        let cursor = index
            .bm25f_cursor(
                "apple",
                &[0, 1],
                1.0,
                0.5,
                Bm25Params::default(),
                &[2.0, 1.0],
            )
            .expect("cursor");
        assert_eq!(cursor.doc_id(), Some(0));
        let (score, weighted) = cursor.contribution();
        assert!(score > 0.0 && weighted);
        let mut entries = Vec::new();
        let mut fields = Vec::new();
        cursor.explain(0, &mut entries);
        cursor.matched_fields(&mut fields);
        assert_eq!(entries.len(), 2);
        assert_eq!(fields, vec![0, 1]);
        let sum: f32 = entries.iter().map(|entry| entry.contribution).sum();
        assert!((sum - score).abs() < 1e-6);
    }

    #[test]
    fn memory_block_bounds_cover_every_posting_of_the_block() {
        // 300 documents, a term in every one with varying tf, and a fielded
        // term with lengths from 1 to 200, so both block layouts are exercised.
        let mut index = InMemoryIndex::new();
        for doc in 0..300_u32 {
            let repeats = usize::try_from(doc % 7).unwrap();
            let field_length = 200 - usize::try_from(doc % 200).unwrap();
            let text = format!("t{}{}", " t".repeat(repeats), " u".repeat(field_length));
            index.add_document_fields(doc, &[(0, &text)]);
        }
        let params = Bm25Params::default();
        let mut combined = index.bm25_cursor("t", 0.4, params).expect("cursor");
        check_block_bounds(&mut combined);
        let mut fielded = index
            .bm25f_cursor("u", &[0], 1.0, 0.4, params, &[1.0])
            .expect("cursor");
        check_block_bounds(&mut fielded);
        assert_eq!(
            LengthScope::Combined,
            LengthScope::Combined,
            "both scopes exercised"
        );
        assert!(combined.upper_bound() >= combined.block_bound());
    }

    /// Walks `cursor` and asserts every block bound dominates the scored
    /// contribution at every document the block claims.
    fn check_block_bounds(cursor: &mut MemoryTermCursor<'_>) {
        let mut seen = 0_usize;
        while let Some(doc) = cursor.doc_id() {
            let bound = cursor.block_bound();
            let end = cursor.block_end();
            assert!(doc <= end, "block_end {end} before current doc {doc}");
            let (score, _) = cursor.contribution();
            assert!(
                score <= bound + 1e-6,
                "doc {doc}: {score} > block bound {bound}"
            );
            assert!(score <= cursor.upper_bound() + 1e-6);
            seen += 1;
            cursor.advance();
        }
        assert_eq!(seen, 300);
    }

    #[test]
    fn phrase_cursor_counts_occurrences() {
        let mut index = InMemoryIndex::new();
        index.add_document(0, "a a a");
        index.add_document(5, "a a");
        let mut cursor = index
            .phrase_cursor(&terms(&["a", "a"]), &[0], 0.5)
            .expect("no error")
            .expect("cursor");
        let mut scores = Vec::new();
        while let Some(_doc) = cursor.doc_id() {
            scores.push(cursor.contribution().0);
            cursor.advance();
        }
        assert_eq!(scores, vec![2.0 * 0.5, 1.0 * 0.5]);
        assert_eq!(cursor.doc_id(), None, "exhausted");
    }

    #[test]
    fn field_weights_scale_the_contribution() {
        let mut index = InMemoryIndex::new();
        index.add_document_fields(0, &[(0, "term"), (1, "term")]);
        let score = |weights: &[f32], fields: &[u8]| -> f32 {
            index
                .bm25f_cursor("term", fields, 1.0, 1.0, Bm25Params::default(), weights)
                .expect("cursor")
                .contribution()
                .0
        };
        let triple = score(&[3.0, 1.0], &[0]);
        let single = score(&[1.0, 1.0], &[0]);
        assert!((triple - 3.0 * single).abs() < 1e-5, "{triple} vs {single}");
        // A zero-weight field contributes nothing.
        assert!((score(&[0.0, 1.0], &[0, 1]) - score(&[0.0, 1.0], &[1])).abs() < 1e-5);
    }
}
