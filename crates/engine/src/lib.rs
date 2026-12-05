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
//! Implemented so far: the biomedical tokenizer ([`tokenizer`]), the query
//! parser ([`query`]), the in-memory inverted index ([`index`]) and the BM25
//! scorer ([`bm25`]), all re-exported at the crate root.

pub mod bm25;
pub mod index;
pub mod query;
pub mod tokenizer;

#[cfg(test)]
mod test_support;

/// BM25 scoring over the in-memory index.
///
/// See [`bm25`] for the formula, the parameters and the deterministic
/// top-k ordering.
pub use bm25::{Bm25, Bm25Params, ScoredDoc};

/// The in-memory inverted index used as the exhaustive reference.
///
/// See [`index`] for the posting representation and the collection
/// statistics.
pub use index::{InMemoryIndex, Posting};

/// Tokenizes biomedical text into normalized terms with source byte offsets.
///
/// See [`tokenizer::tokenize`] for the tokenization rules.
pub use tokenizer::{Token, tokenize};

/// Parses a query string into a [`Query`] abstract syntax tree.
///
/// See [`query::parse`] for the accepted syntax and its graceful degradation
/// rules.
pub use query::{Clause, Field, Query, parse as parse_query};
