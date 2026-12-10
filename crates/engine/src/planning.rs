//! Query planning: which query terms are worth retrieving.
//!
//! Long natural-language queries contain function words and other very common
//! terms whose posting lists dominate retrieval cost without discriminating
//! between documents. This module decides, before retrieval, which analyzed
//! query terms to keep. It is deliberately source-agnostic: the server passes
//! the posting volume read from the segment dictionaries, the offline
//! evaluator passes the posting volume of [`crate::InMemoryIndex`]. Sharing
//! the rule is what keeps the served and evaluated rankings comparable.
//!
//! The rule, in order:
//!
//! 1. Drop English stopwords reported by [`is_stopword`](crate::analysis::is_stopword).
//!    Medical exceptions (`no`, `not`, `without`, ...) are never stopwords.
//! 2. On collections of at least [`MIN_DOCUMENTS_FOR_DF_CAP`] documents, drop
//!    a term whose **mean per-field posting volume** exceeds
//!    [`TermPolicy::max_df_fraction`] of the collection size. The mean is
//!    `posting_volume / field_count`: at most one posting per field per
//!    document, so the ratio is a document-frequency fraction in `0..=1`.
//! 3. Never return an empty term list for a non-empty query: when every term
//!    would be dropped, the original distinct terms are kept and
//!    [`TermPlan::fallback`] reports it.
//!
//! The volume is read from the dictionary (document frequencies), not by
//! decoding posting lists, so planning is cheap. Negated terms, required
//! terms and phrase members are planned by the caller only where it is safe:
//! the server applies the plan to plain free-text terms, never to a phrase or
//! a field filter.
use crate::analysis::is_stopword;
/// Default fraction of the collection at which a term is considered too
/// common to retrieve.
///
/// `0.5` drops function words such as `the`, `of` and `and`, whose per-field
/// document frequency is close to one, while retaining disease and drug terms
/// (typically well below half of a clinical-trial collection).
pub const DEFAULT_MAX_DF_FRACTION: f32 = 0.5;
/// Collections smaller than this skip the document-frequency cap.
///
/// Tiny collections are cheap to scan and a test fixture can legitimately
/// contain a term in most documents; applying the cap there would remove
/// relevant query terms.
pub const MIN_DOCUMENTS_FOR_DF_CAP: u32 = 1000;
/// Why a query term was left out of retrieval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    /// The term is an English stopword (medical exceptions excluded).
    Stopword,
    /// The term's mean per-field document frequency exceeds the cap.
    HighDocumentFrequency,
}
/// Planning switches shared by every caller.
///
/// [`TermPolicy::default`] drops stopwords and applies the default
/// document-frequency cap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermPolicy {
    /// Drop tokens that [`is_stopword`](crate::analysis::is_stopword) reports.
    pub drop_stopwords: bool,
    /// Cap on the mean per-field document frequency, as a fraction of the
    /// collection size. Values at or below zero disable the cap.
    pub max_df_fraction: f32,
}
impl Default for TermPolicy {
    fn default() -> Self {
        Self {
            drop_stopwords: true,
            max_df_fraction: DEFAULT_MAX_DF_FRACTION,
        }
    }
}
impl TermPolicy {
    /// A policy that keeps every term, used to measure the planner's effect.
    pub const NONE: Self = Self {
        drop_stopwords: false,
        max_df_fraction: 0.0,
    };
    /// Whether the document-frequency cap is active for `doc_count`.
    #[must_use]
    pub fn df_cap_active(&self, doc_count: u32) -> bool {
        self.max_df_fraction > 0.0 && doc_count >= MIN_DOCUMENTS_FOR_DF_CAP
    }
}
/// The decision for one query's terms.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TermPlan {
    /// Distinct terms to retrieve, in first-occurrence order.
    pub terms: Vec<String>,
    /// Distinct terms left out of retrieval and why, in first-occurrence order.
    pub dropped: Vec<(String, DropReason)>,
    /// True when every candidate was dropped and the original terms were
    /// kept instead (the never-empty rule).
    pub fallback: bool,
}
impl TermPlan {
    /// Whether `term` was dropped by this plan.
    #[must_use]
    pub fn skips(&self, term: &str) -> bool {
        self.dropped.iter().any(|(dropped, _)| dropped == term)
    }
    /// Number of distinct terms dropped for `reason`.
    #[must_use]
    pub fn dropped_count(&self, reason: DropReason) -> usize {
        self.dropped
            .iter()
            .filter(|(_, dropped)| *dropped == reason)
            .count()
    }
}
/// Plans which of `terms` to retrieve.
///
/// `terms` are analyzed query terms in query order; repeats are collapsed to
/// the first occurrence. `posting_volume(term)` must return the total number
/// of postings for the term across the searched fields, counting a document
/// once per field, and `field_count` is the number of searched fields.
///
/// The function never returns an empty plan for a non-empty `terms` input.
#[must_use]
pub fn plan_terms(
    terms: &[String],
    doc_count: u32,
    field_count: usize,
    policy: TermPolicy,
    mut posting_volume: impl FnMut(&str) -> u64,
) -> TermPlan {
    let mut distinct: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for term in terms {
        if seen.insert(term.as_str()) {
            distinct.push(term.clone());
        }
    }
    if distinct.is_empty() {
        return TermPlan::default();
    }
    let df_cap = policy.df_cap_active(doc_count) && field_count > 0;
    let mut plan = TermPlan::default();
    for term in &distinct {
        if policy.drop_stopwords && is_stopword(term) {
            plan.dropped.push((term.clone(), DropReason::Stopword));
            continue;
        }
        if df_cap {
            // Volumes stay far below 2^53, so the integer-to-f64 conversion
            // is exact enough for this comparison.
            #[allow(clippy::cast_precision_loss)]
            let volume = posting_volume(term) as f64;
            #[allow(clippy::cast_precision_loss)]
            let limit =
                f64::from(doc_count) * f64::from(policy.max_df_fraction) * (field_count as f64);
            if volume > limit {
                plan.dropped
                    .push((term.clone(), DropReason::HighDocumentFrequency));
                continue;
            }
        }
        plan.terms.push(term.clone());
    }
    if plan.terms.is_empty() {
        plan.terms = distinct;
        plan.dropped.clear();
        plan.fallback = true;
    }
    plan
}
#[cfg(test)]
mod tests {
    use super::{DropReason, TermPolicy, plan_terms};
    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }
    #[test]
    fn stopwords_are_dropped_and_medical_exceptions_kept() {
        let policy = TermPolicy::default();
        let plan = plan_terms(
            &terms(&["the", "no", "breast", "cancer", "of"]),
            1_000_000,
            8,
            policy,
            |_| 0,
        );
        assert_eq!(plan.terms, ["no", "breast", "cancer"]);
        assert_eq!(plan.dropped_count(DropReason::Stopword), 2);
        assert!(plan.skips("the"));
        assert!(plan.skips("of"));
        assert!(!plan.skips("no"));
    }
    #[test]
    fn high_frequency_terms_are_dropped_only_on_large_collections() {
        let policy = TermPolicy::default();
        let volume = |term: &str| {
            if term == "cancer" { 4_500_000 } else { 1_000 }
        };
        let large = plan_terms(
            &terms(&["cancer", "melanoma"]),
            1_000_000,
            8,
            policy,
            volume,
        );
        assert_eq!(large.terms, ["melanoma"]);
        assert_eq!(large.dropped_count(DropReason::HighDocumentFrequency), 1);
        // Below the cap threshold the same volume is kept: small fixtures are
        // not planned by document frequency.
        let small = plan_terms(&terms(&["cancer", "melanoma"]), 900, 8, policy, volume);
        assert_eq!(small.terms, ["cancer", "melanoma"]);
    }
    #[test]
    fn the_never_empty_rule_keeps_the_original_terms() {
        let policy = TermPolicy::default();
        // Every term is a stopword: the query must still retrieve something.
        let plan = plan_terms(&terms(&["the", "of"]), 1_000_000, 8, policy, |_| 1);
        assert!(plan.fallback);
        assert_eq!(plan.terms, ["the", "of"]);
        assert!(plan.dropped.is_empty());
    }
    #[test]
    fn duplicates_collapse_to_the_first_occurrence() {
        let policy = TermPolicy::NONE;
        let plan = plan_terms(
            &terms(&["cancer", "breast", "cancer"]),
            10,
            8,
            policy,
            |_| 0,
        );
        assert_eq!(plan.terms, ["cancer", "breast"]);
        assert!(!plan.fallback);
    }
    #[test]
    fn a_disabled_policy_keeps_everything() {
        let plan = plan_terms(
            &terms(&["the", "cancer"]),
            1_000_000,
            8,
            TermPolicy::NONE,
            |_| 1_000_000,
        );
        assert_eq!(plan.terms, ["the", "cancer"]);
        assert!(plan.dropped.is_empty());
    }
}
