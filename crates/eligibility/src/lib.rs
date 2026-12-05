//! Eligibility rule model and patient-profile matching.
//!
//! Responsibilities (PRD section 7.6):
//! - criteria rule model: polarity (inclusion or exclusion), type, extracted
//!   slots, parse confidence and the original text span;
//! - patient profile model, processed in memory only and never logged;
//! - criterion evaluation into satisfied, violated or unknown;
//! - per-trial verdicts (likely eligible, possibly eligible, likely
//!   ineligible) with the exact criteria responsible;
//! - explanations listing each criterion, how it was evaluated and the
//!   profile field used.
//!
//! Output wording is never definitive: matching always says "may be eligible
//! based on the information provided".
