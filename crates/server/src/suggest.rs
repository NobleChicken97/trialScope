//! Prefix suggestions for `GET /api/v1/suggest`.
//!
//! Two sources are merged, deduplicated by term:
//!
//! - the segment term dictionaries, whose keys are `"{field_id}:{term}"`: the
//!   field prefix is stripped and a term seen in several fields counts once;
//! - the concept dictionary surface forms (MeSH/ICD-10/RxNorm), normalized
//!   with the biomedical tokenizer and sorted at load.
//!
//! Suggestions are ranked by document frequency (descending), then by term
//! alphabetically. The work per request is bounded: each source contributes
//! at most [`MAX_SCAN`] examined dictionary entries. Index entries are visited
//! through the per-field ranges of the byte-sorted term dictionary (located by
//! binary search), and the sorted concept forms are scanned from the first
//! entry matching the prefix, so the cap truncates matches rather than
//! skipping the matching region entirely.
//!
//! `doc_freq` of an index term is the posting document count of its best field
//! per segment, summed over segments (a document carrying the term in several
//! fields counts once per segment). For a concept term it is the index
//! document frequency of its first token - the token the prefix matches -
//! which is exact for one-token surface forms and an upper bound for phrases;
//! it is zero when the token is not in the index.

// The public names repeat the module name (`suggest::Suggestion`), which is
// the crate API, so the module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::collections::HashMap;
use std::sync::OnceLock;

use browspriv_indexer::fields::Field;
use serde::Serialize;

use crate::state::AppState;

/// Shortest prefix that produces suggestions; shorter queries return an empty
/// list.
pub const MIN_PREFIX_CHARS: usize = 2;

/// Number of suggestions returned when `limit` is not given.
pub const DEFAULT_LIMIT: usize = 10;

/// Largest accepted `limit`.
pub const MAX_LIMIT: usize = 20;

/// Cap on dictionary entries examined per source in one request.
pub const MAX_SCAN: usize = 10_000;

/// Where a suggestion came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionSource {
    /// A concept dictionary surface form.
    Concept,
    /// An entry of a segment term dictionary.
    Index,
}

/// One suggestion: the completed term, its source and its document frequency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    /// Completed term text (lowercase).
    pub term: String,
    /// Dictionary the term came from.
    pub source: SuggestionSource,
    /// Document frequency used for ranking.
    pub doc_freq: u32,
}

/// Suggestions for `query`, using the process-wide concept dictionary when
/// one is readable.
#[must_use]
pub fn suggest(state: &AppState, query: &str, limit: usize) -> Vec<Suggestion> {
    suggest_with_concepts(state, query, limit, concept_terms())
}

/// Like [`suggest`], with the concept surface forms supplied by the caller.
///
/// `concepts` must be sorted and deduplicated (as [`load_concept_terms`]
/// returns them); `None` restricts the result to index terms.
#[must_use]
pub fn suggest_with_concepts(
    state: &AppState,
    query: &str,
    limit: usize,
    concepts: Option<&[String]>,
) -> Vec<Suggestion> {
    suggest_with_scan_limit(state, query, limit, concepts, MAX_SCAN)
}

/// [`suggest_with_concepts`] with an explicit per-source scan cap, so tests
/// can observe the bound without filling a full [`MAX_SCAN`] dictionary.
fn suggest_with_scan_limit(
    state: &AppState,
    query: &str,
    limit: usize,
    concepts: Option<&[String]>,
    max_scan: usize,
) -> Vec<Suggestion> {
    let prefix = normalize_prefix(query);
    if prefix.chars().count() < MIN_PREFIX_CHARS {
        return Vec::new();
    }
    let limit = limit.clamp(1, MAX_LIMIT);
    let mut merged: HashMap<String, Suggestion> = HashMap::new();
    collect_index_terms(state, &prefix, max_scan, &mut merged);
    if let Some(concepts) = concepts {
        collect_concept_terms(state, concepts, &prefix, max_scan, &mut merged);
    }
    let mut suggestions: Vec<Suggestion> = merged.into_values().collect();
    suggestions.sort_by(|left, right| {
        right
            .doc_freq
            .cmp(&left.doc_freq)
            .then_with(|| left.term.cmp(&right.term))
    });
    suggestions.truncate(limit);
    suggestions
}

/// Trims and lowercases the typed prefix and collapses whitespace runs, so it
/// compares against normalized dictionary terms.
fn normalize_prefix(query: &str) -> String {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Adds up to `max_scan` term-dictionary entries matching `prefix`.
fn collect_index_terms(
    state: &AppState,
    prefix: &str,
    max_scan: usize,
    merged: &mut HashMap<String, Suggestion>,
) {
    let mut examined = 0_usize;
    // Document frequency per term over the whole index: the best field of
    // each segment, summed over segments (segments partition the documents).
    let mut index_freqs: HashMap<String, u32> = HashMap::new();
    'segments: for segment in &state.segments {
        let terms = segment.terms();
        let mut per_segment: HashMap<&str, u32> = HashMap::new();
        'fields: for field in Field::ALL {
            let lower = format!("{}:{prefix}", field.id());
            let upper = format!("{}:{prefix}\u{10FFFF}", field.id());
            let start = terms.partition_point(|entry| entry.term.as_str() < lower.as_str());
            let end = terms.partition_point(|entry| entry.term.as_str() < upper.as_str());
            for entry in &terms[start..end] {
                if examined >= max_scan {
                    break 'fields;
                }
                examined += 1;
                // Every key is "{field_id}:{term}"; the field id is numeric, so
                // the first colon is the separator.
                let Some((_, term)) = entry.term.split_once(':') else {
                    continue;
                };
                let slot = per_segment.entry(term).or_insert(0);
                *slot = (*slot).max(entry.doc_freq);
            }
        }
        for (term, doc_freq) in per_segment {
            let total = index_freqs.entry(term.to_owned()).or_insert(0);
            *total = total.saturating_add(doc_freq);
        }
        if examined >= max_scan {
            break 'segments;
        }
    }
    for (term, doc_freq) in index_freqs {
        merge(merged, &term, SuggestionSource::Index, doc_freq);
    }
}

/// Adds up to `max_scan` concept surface forms matching `prefix`.
fn collect_concept_terms(
    state: &AppState,
    concepts: &[String],
    prefix: &str,
    max_scan: usize,
    merged: &mut HashMap<String, Suggestion>,
) {
    let upper = format!("{prefix}\u{10FFFF}");
    let start = concepts.partition_point(|term| term.as_str() < prefix);
    let end = concepts.partition_point(|term| term.as_str() < upper.as_str());
    let mut frequencies: HashMap<&str, u32> = HashMap::new();
    for (examined, term) in concepts[start..end].iter().enumerate() {
        if examined >= max_scan {
            break;
        }
        let first = term
            .split_once(' ')
            .map_or(term.as_str(), |(first, _)| first);
        let doc_freq = *frequencies
            .entry(first)
            .or_insert_with(|| index_doc_freq(state, first));
        merge(merged, term, SuggestionSource::Concept, doc_freq);
    }
}

/// Index document frequency of `token`: the best field per segment, summed
/// over segments.
fn index_doc_freq(state: &AppState, token: &str) -> u32 {
    let mut total = 0_u32;
    for segment in &state.segments {
        let mut best = 0_u32;
        for field in Field::ALL {
            best = best.max(segment.doc_freq(&field.term_key(token)));
        }
        total = total.saturating_add(best);
    }
    total
}

/// Merges one candidate into `merged`, keeping the higher document frequency.
///
/// On a tie the index source wins: its count is an exact posting count for a
/// one-token term, while a concept phrase's count is an upper bound.
fn merge(
    merged: &mut HashMap<String, Suggestion>,
    term: &str,
    source: SuggestionSource,
    doc_freq: u32,
) {
    match merged.get_mut(term) {
        Some(existing) => {
            if doc_freq > existing.doc_freq
                || (doc_freq == existing.doc_freq && source == SuggestionSource::Index)
            {
                existing.doc_freq = doc_freq;
                existing.source = source;
            }
        }
        None => {
            merged.insert(
                term.to_owned(),
                Suggestion {
                    term: term.to_owned(),
                    source,
                    doc_freq,
                },
            );
        }
    }
}

/// Process-wide concept surface forms, loaded once.
static CONCEPT_TERMS: OnceLock<Option<Vec<String>>> = OnceLock::new();

/// Sorted, deduplicated surface forms of the concept dictionary, or `None`
/// when no dictionary file is readable.
fn concept_terms() -> Option<&'static [String]> {
    CONCEPT_TERMS.get_or_init(load_concept_terms).as_deref()
}

/// Reads the ontology TSVs and collects their term and canonical columns.
///
/// Returns `None` when no dictionary text is available, so the endpoint falls
/// back to index terms instead of failing.
fn load_concept_terms() -> Option<Vec<String>> {
    let texts = crate::search::ontology_texts();
    if texts.is_empty() {
        return None;
    }
    let mut terms: Vec<String> = Vec::new();
    for text in &texts {
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.split('\t');
            let (Some(_source), Some(_concept_id), Some(canonical), Some(term)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            for raw in [term, canonical] {
                let normalized = normalize_term(raw);
                if !normalized.is_empty() {
                    terms.push(normalized);
                }
            }
        }
    }
    terms.sort_unstable();
    terms.dedup();
    (!terms.is_empty()).then_some(terms)
}

/// Normalizes a dictionary term to the tokenizer's space-joined lowercase
/// form, the same form [`crate::search`] matches.
fn normalize_term(text: &str) -> String {
    browspriv_engine::tokenize(text)
        .iter()
        .map(|token| token.term.as_ref())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::{
        MAX_LIMIT, Suggestion, SuggestionSource, suggest_with_concepts, suggest_with_scan_limit,
    };
    use crate::fixtures::state_from_docs;
    use crate::state::AppState;

    /// Sorted concept surface forms, as the loader returns them.
    fn concepts(terms: &[&str]) -> Vec<String> {
        let mut terms: Vec<String> = terms.iter().map(|term| (*term).to_owned()).collect();
        terms.sort();
        terms
    }

    /// Terms of a suggestion list, in order.
    fn terms(suggestions: &[Suggestion]) -> Vec<&str> {
        suggestions.iter().map(|item| item.term.as_str()).collect()
    }

    /// One state over `docs`.
    fn state(docs: &[serde_json::Value]) -> (tempfile::TempDir, Arc<AppState>) {
        state_from_docs(docs)
    }

    #[test]
    fn prefix_matching_is_case_insensitive() {
        let (_dir, state) = state(&[json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast cancer",
        })]);
        let concepts = concepts(&["breast neoplasms"]);
        let suggestions = suggest_with_concepts(&state, "BREA", 10, Some(&concepts));
        let terms = terms(&suggestions);
        assert!(terms.contains(&"breast"), "{terms:?}");
        assert!(terms.contains(&"breast neoplasms"), "{terms:?}");
    }

    #[test]
    fn ranks_by_document_frequency_then_alphabetically() {
        let (_dir, state) = state(&[
            json!({"nct_id": "NCT00000001", "brief_title": "diabetes"}),
            json!({"nct_id": "NCT00000002", "brief_title": "diabetes"}),
            json!({"nct_id": "NCT00000003", "brief_title": "diet"}),
        ]);
        // "diabetes" occurs in two documents, "diet" in one. The two concept
        // phrases share the first token "diabetes" and tie at 2, so they are
        // ordered alphabetically.
        let concepts = concepts(&[
            "diabetes mellitus",
            "diabetes insipidus",
            "dietary counseling",
        ]);
        let suggestions = suggest_with_concepts(&state, "di", 10, Some(&concepts));
        assert_eq!(
            terms(&suggestions),
            [
                "diabetes",
                "diabetes insipidus",
                "diabetes mellitus",
                "diet",
                "dietary counseling",
            ]
        );
    }

    #[test]
    fn limit_is_clamped_to_one_through_max() {
        let (_dir, state) = state(&[json!({"nct_id": "NCT00000001", "brief_title": "alpha"})]);
        let concepts: Vec<String> = (0..30).map(|id| format!("aa{id:02}")).collect();
        assert_eq!(
            suggest_with_concepts(&state, "aa", 100, Some(&concepts)).len(),
            MAX_LIMIT
        );
        assert_eq!(
            suggest_with_concepts(&state, "aa", 0, Some(&concepts)).len(),
            1
        );
        assert_eq!(
            suggest_with_concepts(&state, "aa", 5, Some(&concepts)).len(),
            5
        );
    }

    #[test]
    fn short_prefixes_return_nothing() {
        let (_dir, state) = state(&[json!({"nct_id": "NCT00000001", "brief_title": "diabetes"})]);
        let concepts = concepts(&["diabetes mellitus"]);
        for query in ["", " ", "d", "  d  "] {
            assert!(
                suggest_with_concepts(&state, query, 10, Some(&concepts)).is_empty(),
                "{query:?}"
            );
        }
    }

    #[test]
    fn without_a_dictionary_only_index_terms_are_suggested() {
        let (_dir, state) = state(&[json!({
            "nct_id": "NCT00000001",
            "brief_title": "breast cancer",
        })]);
        let suggestions = suggest_with_concepts(&state, "br", 10, None);
        let terms = terms(&suggestions);
        assert!(terms.contains(&"breast"), "{terms:?}");
        assert!(
            suggestions
                .iter()
                .all(|item| item.source == SuggestionSource::Index)
        );
    }

    #[test]
    fn concept_terms_merge_with_index_terms() {
        let (_dir, state) = state(&[json!({
            "nct_id": "NCT00000001",
            "brief_title": "breast cancer",
        })]);
        let concepts = concepts(&["breast", "breast neoplasms"]);
        let suggestions = suggest_with_concepts(&state, "bre", 10, Some(&concepts));
        let breast: Vec<&Suggestion> = suggestions
            .iter()
            .filter(|item| item.term == "breast")
            .collect();
        assert_eq!(breast.len(), 1, "deduplicated across sources");
        assert_eq!(breast[0].source, SuggestionSource::Index);
        assert!(suggestions.iter().any(|item| {
            item.term == "breast neoplasms" && item.source == SuggestionSource::Concept
        }));
    }

    #[test]
    fn the_scan_cap_bounds_each_source() {
        let (_dir, state) = state(&[json!({"nct_id": "NCT00000001", "brief_title": "alpha"})]);
        let concepts: Vec<String> = (0..10).map(|id| format!("aa{id:02}")).collect();
        // Concept source: only the first three matching surface forms are
        // examined, so only they can be returned.
        let suggestions = suggest_with_scan_limit(&state, "aa", 10, Some(&concepts), 3);
        assert_eq!(terms(&suggestions), ["aa00", "aa01", "aa02"]);

        // Index source: with a cap of one, only the first matching dictionary
        // entry is examined.
        let suggestions = suggest_with_scan_limit(&state, "al", 10, None, 1);
        assert_eq!(terms(&suggestions), ["alpha"]);
    }
}
