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
//!
//! Implemented so far: the criterion rule model ([`criterion`]), the patient
//! profile ([`profile`]), conservative criterion matching ([`matcher`]) and
//! the explanation renderer ([`explanation`]), re-exported at the crate root.

pub mod criterion;
pub mod explanation;
pub mod matcher;
pub mod profile;
pub mod relevance;

/// The structured criterion rule model and its slots.
///
/// See [`criterion`] for the polarity, kind and slot definitions.
pub use criterion::{Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet, Slots};

/// Explanations for a trial match: per-criterion lines and unknown groups.
///
/// See [`explanation`] for the rendering rules.
pub use explanation::{CriterionEvaluation, Explanation, UnknownGroup, explain};

/// Criterion evaluation and trial-level verdicts.
///
/// See [`matcher`] for the verdict table and the conservative matching rules,
/// and [`MAY_BE_ELIGIBLE_WORDING`] for the only affirmative sentence.
pub use matcher::{
    CriterionResult, Evaluation, MAY_BE_ELIGIBLE_WORDING, MatchConfig, TrialMatch, Verdict,
    evaluate_criterion, evaluate_ruleset, may_be_eligible_wording,
};

/// The patient profile model, in memory only.
///
/// See [`profile`] for the fields and the missing-information semantics.
pub use profile::{LabValue, PatientProfile, Sex};

/// Disease and gene relevance scoring, the ranking signal for match results.
///
/// See [`relevance`] for the score definition, the normalization tables and
/// every configurable weight.
pub use relevance::{
    DemographicMatch, DiseaseLevel, DiseaseMatch, GeneLevel, GeneMatch, Relevance, RelevanceConfig,
    TrialText, parse_biomarker, relevance as score_relevance,
};
