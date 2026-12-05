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
//! Implemented so far: the biomedical tokenizer ([`tokenizer`]) and the query
//! parser ([`query`]), both re-exported at the crate root.

pub mod query;
pub mod tokenizer;

#[cfg(test)]
mod test_support;

/// Tokenizes biomedical text into normalized terms with source byte offsets.
///
/// See [`tokenizer::tokenize`] for the tokenization rules.
pub use tokenizer::{Token, tokenize};

/// Parses a query string into a [`Query`] abstract syntax tree.
///
/// See [`query::parse`] for the accepted syntax and its graceful degradation
/// rules.
pub use query::{Clause, Field, Query, parse as parse_query};
