//! Deterministic query engine for the browsPriv clinical-trial search.
//!
//! Responsibilities (PRD section 7.4):
//! - memory-mapped segment readers;
//! - query parser for free text, quoted phrases, minus terms and field
//!   filters (`condition:`, `intervention:`, `phase:`, `status:`, `country:`);
//! - retrieval strategies: exhaustive reference, `MaxScore`, WAND and
//!   Block-Max WAND;
//! - BM25F scoring with deterministic tie-breaking by document ID;
//! - structured filter integration (pre- or post-filtering, chosen by
//!   measurement);
//! - phrase queries via positions.
//!
//! This crate performs no network I/O.
//!
//! Implemented so far: the biomedical tokenizer ([`tokenizer`]), optional
//! stopword removal and stemming ([`analysis`]), the query parser
//! ([`query`]), the in-memory inverted index with token positions and phrase
//! matching ([`index`]), the BM25 scorer with phrase scoring ([`bm25`]), the
//! field-weighted BM25F scorer ([`bm25f`]), the dynamic pruning retrievers
//! ([`pruning`]), the query planner ([`planning`]), the immutable segment
//! format definition and checksum ([`segment`]), the posting-list codec
//! ([`postings`]), the memory-mapped segment reader ([`segment_reader`]), the
//! posting-source abstraction with the exact document-frequency cache
//! ([`source`]), the segment-backed source with block-at-a-time cursors
//! ([`segment_index`]), the served BM25F Block-Max WAND retriever
//! ([`bm25f_retriever`]) and the reranker model parser, scorer and feature
//! assembly ([`rerank`]), all re-exported at the crate root.

// Test code uses concise assertion styles that the pedantic lint set flags;
// production code keeps the strict set.
#![cfg_attr(
    test,
    allow(
        clippy::assert_is_empty,
        clippy::format_push_string,
        clippy::manual_assert_eq
    )
)]

pub mod analysis;
pub mod bm25;
pub mod bm25f;
pub mod bm25f_retriever;
pub mod concepts;
pub mod index;
pub mod planning;
pub mod postings;
pub mod pruning;
pub mod query;
pub mod rerank;
pub mod scoring;
pub mod segment;
pub mod segment_index;
pub mod segment_reader;
pub mod source;
pub mod spell;
pub mod tokenizer;

#[cfg(test)]
mod test_support;

/// BM25 scoring over the in-memory index.
///
/// See [`bm25`] for the formula, the parameters and the deterministic
/// top-k ordering.
pub use bm25::{Bm25, Bm25Params, ScoredDoc};

/// BM25F scoring over the field-aware in-memory index.
///
/// See [`bm25f`] for the per-field formula, the field weights and the
/// collection-wide IDF.
pub use bm25f::Bm25f;

/// The in-memory inverted index used as the exhaustive reference.
///
/// See [`index`] for the posting representation and the collection
/// statistics.
pub use index::{InMemoryIndex, Posting};

/// Dynamic pruning retrieval (`WAND`, `MaxScore`, Block-Max WAND) with the
/// same exact top-k as the exhaustive scorer.
///
/// See [`pruning`] for the upper bounds, the exactness argument and the work
/// counters.
pub use pruning::{BlockMaxWand, MaxScore, PruningStats, Wand};

/// Tokenizes biomedical text into normalized terms with source byte offsets.
///
/// See [`tokenizer::tokenize`] for the tokenization rules.
pub use tokenizer::{Token, tokenize};

/// Optional stopword removal and stemming on top of tokenization.
///
/// See [`analysis`] for the stopword list, the medical exceptions and the
/// stemmers.
pub use analysis::{AnalyzerConfig, Stemmer, tokenize_with};

/// Parses a query string into a [`Query`] abstract syntax tree.
///
/// See [`query::parse`] for the accepted syntax and its graceful degradation
/// rules.
pub use query::{Clause, Field, Query, parse as parse_query};

/// Concept normalization and query expansion over an ontology dictionary.
///
/// See [`concepts`] for the TSV format, the Aho-Corasick matcher and the
/// expansion weights.
pub use concepts::{
    ConceptDictionary, ConceptError, ConceptMatch, Concepts, EXACT_WEIGHT, EXPANDED_WEIGHT,
    ExpandedTerm,
};

/// Read-only access to one immutable, memory-mapped segment file.
///
/// See [`segment_reader`] for the open-time validation and the posting and
/// block-metadata accessors.
pub use segment_reader::{SegmentReader, TermEntry};

pub use segment_index::{PrewarmStats, SegmentIndex};
/// The posting-source seam shared by the in-memory and segment-backed indexes.
///
/// See [`source`] for the cursor contract and the exact document-frequency
/// cache; [`segment_index`] for the block-at-a-time segment source.
pub use source::{
    CursorStats, DfCache, DfCacheStats, FIELD_SLOTS, PostingsSource, SegmentedSource, SourceError,
    TermContribution, TermCursor,
};

/// Zero-results "did you mean" correction over index vocabulary.
///
/// See [`spell`] for the eligibility rules, distance thresholds and ranking.
pub use spell::{Correction, TokenFix, VocabTerm, correct_query, correct_query_with_df};

/// The served BM25F Block-Max WAND retriever.
///
/// See [`bm25f_retriever`] for the query plan, the filter hook and the
/// explanation output.
pub use bm25f_retriever::{
    PhraseQuery, QueryPlan, RankedDocument, RetrievalStats, RetrieverConfig, TermQuery, retrieve,
    retrieve_parallel,
};

/// The segment format version this build writes and the oldest it reads.
///
/// See [`segment`] for the byte layout, the checksum and the manifest.
pub use segment::{
    FORMAT_VERSION, OLDEST_READ_VERSION, SegmentError, SegmentManifest, SegmentMeta,
    SegmentSummary, crc32,
};
