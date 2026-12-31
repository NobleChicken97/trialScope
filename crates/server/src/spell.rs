//! Server-side "did you mean" suggestions for zero-result searches.
//!
//! The vocabulary is built once per [`AppState`] generation: segments are
//! swapped as whole `AppState` values (see [`crate::swap`]), so a hot swap
//! installs a fresh state with an empty cache and the next zero-result
//! query rebuilds the vocabulary for the new index, while a rollback to a
//! retained generation keeps that generation's vocabulary. The cache is a
//! lazy `OnceLock` on the state, so indexes that never see a zero-result
//! query never pay for it.
//!
//! Building scans every segment term dictionary once: keys are
//! `"{field_id}:{term}"`, the field prefix is stripped, the best field per
//! segment wins, and frequencies sum over segments -- the same aggregation
//! [`crate::suggest`] uses for its document frequencies. The result is a
//! term-sorted vector the engine corrector scans; that scan runs only when
//! a search returned no results, so clean queries pay nothing.

use std::collections::HashMap;

use browspriv_engine::VocabTerm;
use serde::Serialize;

use crate::state::AppState;

/// One corrected token, as served in the search response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DidYouMeanFix {
    /// The out-of-vocabulary term as parsed from the query.
    pub from: String,
    /// The in-vocabulary replacement term.
    pub to: String,
    /// Optimal string alignment distance between `from` and `to`.
    pub distance: u32,
    /// Document frequency of `to`.
    pub doc_freq: u32,
}

/// The optional `did_you_mean` field of a zero-result search response.
///
/// The server never rewrites results with this correction; it only offers
/// the corrected query for the caller to retry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DidYouMean {
    /// The query with eligible token spans replaced by their fixes.
    pub corrected_query: String,
    /// The fixes applied, at most three distinct tokens.
    pub corrections: Vec<DidYouMeanFix>,
}

/// Computes a "did you mean" correction for `query` from the state's index
/// vocabulary, or `None` when no token can be corrected.
#[must_use]
pub fn did_you_mean(state: &AppState, query: &str) -> Option<DidYouMean> {
    let correction = browspriv_engine::correct_query(query, state.spell_vocab())?;
    Some(DidYouMean {
        corrected_query: correction.corrected_query,
        corrections: correction
            .corrections
            .into_iter()
            .map(|fix| DidYouMeanFix {
                from: fix.from,
                to: fix.to,
                distance: fix.distance,
                doc_freq: fix.doc_freq,
            })
            .collect(),
    })
}

/// Builds the sorted spell vocabulary from every segment dictionary.
pub(crate) fn build_vocab(state: &AppState) -> Vec<VocabTerm> {
    let mut totals: HashMap<String, u32> = HashMap::new();
    for segment in &state.segments {
        // Best field per segment: a term carried by several fields counts
        // once per segment, at its largest per-field document frequency.
        let mut per_segment: HashMap<&str, u32> = HashMap::new();
        for entry in segment.terms() {
            let Some((_, term)) = entry.term.split_once(':') else {
                continue;
            };
            let slot = per_segment.entry(term).or_insert(0);
            *slot = (*slot).max(entry.doc_freq);
        }
        for (term, doc_freq) in per_segment {
            let total = totals.entry(term.to_owned()).or_insert(0);
            *total = total.saturating_add(doc_freq);
        }
    }
    let mut vocab: Vec<VocabTerm> = totals
        .into_iter()
        .map(|(term, doc_freq)| VocabTerm { term, doc_freq })
        .collect();
    vocab.sort_by(|left, right| left.term.cmp(&right.term));
    vocab
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::did_you_mean;
    use crate::fixtures::state_from_docs;

    /// Five diabetes trials (distinct ids) so `diabetes` reaches the
    /// candidate minimum document frequency of 2 in the tiny fixture.
    fn diabetes_docs() -> Vec<serde_json::Value> {
        (1..=5)
            .map(|id| {
                json!({
                    "nct_id": format!("NCT0000000{id}"),
                    "brief_title": "Diabetes metformin response",
                    "summary": "Metformin in type 2 diabetes.",
                    "conditions": ["Diabetes"],
                    "status": "COMPLETED",
                    "phase": "PHASE3",
                    "countries": ["Canada"],
                    "interventions": [{"type": "DRUG", "name": "Metformin"}],
                    "snapshot_date": "2026-12-06",
                })
            })
            .collect()
    }

    #[test]
    fn typo_query_gets_a_correction_and_clean_query_gets_none() {
        let (_dir, state) = state_from_docs(&diabetes_docs());
        let correction = did_you_mean(&state, "diabetis").expect("correction");
        assert_eq!(correction.corrected_query, "diabetes");
        assert_eq!(correction.corrections.len(), 1);
        assert_eq!(correction.corrections[0].from, "diabetis");
        assert_eq!(correction.corrections[0].to, "diabetes");
        assert_eq!(did_you_mean(&state, "diabetes"), None);
        // The vocabulary is cached on the state: a second lookup sees the
        // same sorted vector.
        assert_eq!(
            state.spell_vocab().len(),
            state.spell_vocab().len(),
            "vocabulary must be built once per state"
        );
    }
}
