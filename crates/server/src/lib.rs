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
