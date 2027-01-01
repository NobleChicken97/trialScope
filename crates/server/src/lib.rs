//! HTTP server for the browsPriv API.
//!
//! Responsibilities (PRD section 7.4):
//! - axum endpoints: search, explain, match (patient profile against
//!   eligibility), trial detail, suggest, stats, health, metrics and admin
//!   (authenticated, never public);
//! - rate limiting, input size limits and timeouts;
//! - query result caching tied to the index version;
//! - atomic index version swap with instant rollback;
//! - best-window snippet generation with highlighting.
//!
//! Implemented so far (checkpoints 13 and 17): read-only search over the
//! on-disk index with per-term ranking explanations, best-window snippets,
//! trial detail from the document store, stats and health endpoints, an input
//! cap, a global request timeout and a query cache tied to the index version;
//! plus the match endpoint that evaluates a patient profile against the parsed
//! eligibility rules and groups the explained verdicts.

pub mod brief;
pub mod export;
pub mod fhir;
pub mod logging;
pub mod matching;
pub mod metrics;
pub mod profile;
pub mod ranking;
pub mod rate_limit;
pub mod records;
pub mod routes;
pub mod rules;
pub mod search;
pub mod snippet;
pub mod spell;
pub mod state;
pub mod suggest;
pub mod swap;

#[cfg(test)]
pub(crate) mod fixtures;

/// Safety statement returned in every JSON response.
///
/// The project is informational only: it is not a medical device and never
/// gives medical advice.
pub const SAFETY_STATEMENT: &str =
    "Informational and educational project. Not a medical device and not medical advice.";
