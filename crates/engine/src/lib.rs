//! Deterministic query engine for the browsPriv clinical-trial search.
//!
//! Responsibilities (PRD section 7.4):
//! - memory-mapped segment readers;
//! - query parser for free text, quoted phrases, minus terms and field
//!   filters (`condition:`, `intervention:`, `phase:`, `status:`, `country:`);
//! - retrieval strategies: exhaustive reference, MaxScore, WAND and
//!   Block-Max WAND;
//! - BM25F scoring with deterministic tie-breaking by document ID;
//! - structured filter integration (pre- or post-filtering, chosen by
//!   measurement);
//! - phrase queries via positions.
//!
//! This crate performs no network I/O.
