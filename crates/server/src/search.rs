//! Search over the on-disk index with per-term ranking explanations.
//!
//! Query terms come from the engine's query parser, then are re-normalized to
//! the index analyzer (the checkpoint-5 builder lowercases and splits on
//! non-alphanumerics). For every term the segment posting lists of all eight
//! field namespaces are merged into one document-frequency table, and a
//! BM25F-lite score is accumulated: one field set with weight `1.0` per field,
//! the Lucene IDF form and `k1 = 1.2`, `b = 0.75`. The top `k` documents keep
//! the engine's deterministic tie-break: score descending, then document id
//! ascending.

// The public names repeat the module name (`search::SearchResult`), which is
// the crate API, so the module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use browspriv_engine::query::{Clause, Field as QueryField};
use browspriv_indexer::SegmentError;
use browspriv_indexer::fields::Field;
use browspriv_indexer::for_each_token;
use serde::Serialize;
use serde_json::Value;

use crate::snippet::{SNIPPET_MAX_CHARS, make_snippet};
use crate::state::AppState;

/// Term-frequency saturation parameter (the engine default).
pub const K1: f32 = 1.2;

/// Length-normalization parameter (the engine default).
pub const B: f32 = 0.75;

/// Every indexed field, in field-id order.
const ALL_FIELDS: [Field; 8] = Field::ALL;

/// Fields a `condition:` filter restricts to.
const CONDITION_FIELDS: [Field; 2] = [Field::Conditions, Field::MeshConditions];

/// Fields an `intervention:` filter restricts to.
const INTERVENTION_FIELDS: [Field; 1] = [Field::Interventions];

/// Fields a `title:` filter restricts to.
const TITLE_FIELDS: [Field; 2] = [Field::BriefTitle, Field::OfficialTitle];

/// Snippet preference order: the first matched field wins.
const SNIPPET_ORDER: [Field; 8] = [
    Field::BriefTitle,
    Field::Summary,
    Field::Conditions,
    Field::Interventions,
    Field::EligibilityText,
    Field::MeshConditions,
    Field::OfficialTitle,
    Field::Description,
];

/// One term's contribution to one document's score.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TermExplanation {
    /// The normalized query term.
    pub term: String,
    /// Inverse document frequency of the term over the whole index.
    pub idf: f32,
    /// BM25 contribution of the term to this document's score.
    pub contribution: f32,
}

/// The ranking explanation of one result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Explanation {
    /// Per-term contributions, in query order.
    pub terms: Vec<TermExplanation>,
}

/// One ranked search hit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResult {
    /// ClinicalTrials.gov identifier.
    pub nct_id: String,
    /// Brief registry title.
    pub title: String,
    /// Recruitment status.
    pub status: Option<String>,
    /// Phase string.
    pub phase: Option<String>,
    /// Condition names.
    pub conditions: Vec<String>,
    /// Best-window snippet with `<mark>` highlights.
    pub snippet: String,
    /// BM25F-lite score.
    pub score: f32,
    /// Per-term ranking explanation.
    pub explanation: Explanation,
}

/// Errors raised while searching.
#[derive(Debug)]
pub enum SearchError {
    /// A segment posting list could not be decoded.
    Segment(SegmentError),
}

impl fmt::Display for SearchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Segment(error) => write!(formatter, "segment error: {error}"),
        }
    }
}

impl std::error::Error for SearchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Segment(error) => Some(error),
        }
    }
}

impl From<SegmentError> for SearchError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}

/// One expanded query term and how it constrains the result set.
struct TermSpec {
    /// Index-normalized term.
    term: String,
    /// Field namespaces the term may match in.
    fields: &'static [Field],
    /// Whether documents must contain the term.
    required: bool,
    /// Whether documents containing the term are excluded.
    negated: bool,
}

/// A structured filter applied to the candidate documents.
enum MetaFilter {
    /// Recruitment status, matched case-insensitively.
    Status {
        /// Status value from the query.
        wanted: String,
        /// Whether the filter is negated.
        negated: bool,
    },
    /// Phase, matched case-insensitively as a substring.
    Phase {
        /// Phase value from the query.
        wanted: String,
        /// Whether the filter is negated.
        negated: bool,
    },
    /// Country, matched case-insensitively against the record's list.
    Country {
        /// Country value from the query.
        wanted: String,
        /// Whether the filter is negated.
        negated: bool,
    },
}

/// Runs `query` against the on-disk index and returns at most `k` results.
///
/// Free-text terms are scored BM25-style; quoted phrases and field filters act
/// as required terms (a phrase is an AND of its terms in v1, since segment
/// posting lists carry no positions); `-` clauses exclude documents.
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn search(state: &AppState, query: &str, k: usize) -> Result<Vec<SearchResult>, SearchError> {
    if k == 0 {
        return Ok(Vec::new());
    }
    let parsed = browspriv_engine::parse_query(query);
    let mut specs: Vec<TermSpec> = Vec::new();
    let mut filters: Vec<MetaFilter> = Vec::new();

    for clause in &parsed.clauses {
        match clause {
            Clause::Term { term, negated } => {
                expand_term(term, &ALL_FIELDS, false, *negated, &mut specs);
            }
            Clause::Phrase { terms, negated, .. } => {
                for term in terms {
                    expand_term(term, &ALL_FIELDS, true, *negated, &mut specs);
                }
            }
            Clause::Filter {
                field,
                value,
                negated,
            } => match field {
                QueryField::Condition => {
                    expand_term(value, &CONDITION_FIELDS, true, *negated, &mut specs);
                }
                QueryField::Intervention => {
                    expand_term(value, &INTERVENTION_FIELDS, true, *negated, &mut specs);
                }
                QueryField::Title => {
                    expand_term(value, &TITLE_FIELDS, true, *negated, &mut specs);
                }
                QueryField::Status => filters.push(MetaFilter::Status {
                    wanted: value.clone(),
                    negated: *negated,
                }),
                QueryField::Phase => filters.push(MetaFilter::Phase {
                    wanted: value.clone(),
                    negated: *negated,
                }),
                QueryField::Country => filters.push(MetaFilter::Country {
                    wanted: value.clone(),
                    negated: *negated,
                }),
            },
        }
    }

    let Scored {
        scores,
        mut explanations,
        matched_fields,
        required_sets,
        excluded,
    } = score_specs(state, &specs)?;

    let mut candidates: Vec<(u32, f32)> = scores
        .into_iter()
        .filter(|(doc_id, _)| required_sets.iter().all(|set| set.contains(doc_id)))
        .filter(|(doc_id, _)| !excluded.contains(doc_id))
        .filter(|(doc_id, _)| {
            filters
                .iter()
                .all(|filter| filter_matches(state, *doc_id, filter))
        })
        .collect();

    candidates.sort_unstable_by(|(left_id, left_score), (right_id, right_score)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| left_id.cmp(right_id))
    });
    candidates.truncate(k);

    let mut results = Vec::with_capacity(candidates.len());
    for (doc_id, score) in candidates {
        let index = doc_index(doc_id);
        let meta = &state.docs[index];
        let explanation = Explanation {
            terms: explanations.remove(&doc_id).unwrap_or_default(),
        };
        let terms: Vec<String> = explanation
            .terms
            .iter()
            .map(|term| term.term.clone())
            .collect();
        let field = matched_fields
            .get(&doc_id)
            .copied()
            .unwrap_or(Field::Summary);
        results.push(SearchResult {
            nct_id: meta.nct_id.clone(),
            title: meta.brief_title.clone().unwrap_or_default(),
            status: meta.status.clone(),
            phase: meta.phase.clone(),
            conditions: meta.conditions.clone(),
            snippet: build_snippet(state, doc_id, field, &terms),
            score,
            explanation,
        });
    }
    Ok(results)
}

/// Accumulated scoring state over every query term.
struct Scored {
    /// BM25F-lite score per document.
    scores: HashMap<u32, f32>,
    /// Per-term contributions per document, in query order.
    explanations: HashMap<u32, Vec<TermExplanation>>,
    /// Best (highest-priority) matched field per document.
    matched_fields: HashMap<u32, Field>,
    /// Document sets of required terms (all must contain a candidate).
    required_sets: Vec<BTreeSet<u32>>,
    /// Documents excluded by negated terms.
    excluded: BTreeSet<u32>,
}

/// Scores every expanded term against the segments.
fn score_specs(state: &AppState, specs: &[TermSpec]) -> Result<Scored, SearchError> {
    let mut scores: HashMap<u32, f32> = HashMap::new();
    let mut explanations: HashMap<u32, Vec<TermExplanation>> = HashMap::new();
    let mut matched_fields: HashMap<u32, Field> = HashMap::new();
    let mut required_sets: Vec<BTreeSet<u32>> = Vec::new();
    let mut excluded: BTreeSet<u32> = BTreeSet::new();
    let mut seen_terms: BTreeSet<String> = BTreeSet::new();

    #[allow(clippy::cast_precision_loss)] // 9k documents stay exact in f32.
    let document_count = state.document_count() as f32;

    for spec in specs {
        let mut frequencies: BTreeMap<u32, u32> = BTreeMap::new();
        let mut field_hits: HashMap<u32, Field> = HashMap::new();
        for segment in &state.segments {
            for field in spec.fields {
                let key = field.term_key(&spec.term);
                for (doc_id, frequency) in segment.postings(&key)? {
                    *frequencies.entry(doc_id).or_insert(0) += frequency;
                    field_hits.entry(doc_id).or_insert(*field);
                }
            }
        }

        if spec.negated {
            excluded.extend(frequencies.keys().copied());
            continue;
        }
        if spec.required {
            required_sets.push(frequencies.keys().copied().collect());
        }
        if frequencies.is_empty() || !seen_terms.insert(spec.term.clone()) {
            continue;
        }

        #[allow(clippy::cast_precision_loss)] // Posting counts stay far below 2^24.
        let document_frequency = frequencies.len() as f32;
        let idf =
            (1.0 + (document_count - document_frequency + 0.5) / (document_frequency + 0.5)).ln();

        for (doc_id, frequency) in frequencies {
            let index = doc_index(doc_id);
            let length = state.doc_lengths.get(index).copied().unwrap_or(0);
            #[allow(clippy::cast_precision_loss)] // Token counts stay far below 2^24.
            let term_frequency = frequency as f32;
            #[allow(clippy::cast_precision_loss)] // Token counts stay far below 2^24.
            let length_f32 = length as f32;
            let length_norm = if state.avgdl > 0.0 {
                1.0 - B + B * (length_f32 / state.avgdl)
            } else {
                1.0
            };
            let contribution =
                idf * term_frequency * (K1 + 1.0) / (term_frequency + K1 * length_norm);

            *scores.entry(doc_id).or_insert(0.0) += contribution;
            explanations
                .entry(doc_id)
                .or_default()
                .push(TermExplanation {
                    term: spec.term.clone(),
                    idf,
                    contribution,
                });
            if let Some(field) = field_hits.get(&doc_id) {
                matched_fields
                    .entry(doc_id)
                    .and_modify(|current| {
                        if snippet_priority(*field) < snippet_priority(*current) {
                            *current = *field;
                        }
                    })
                    .or_insert(*field);
            }
        }
    }

    Ok(Scored {
        scores,
        explanations,
        matched_fields,
        required_sets,
        excluded,
    })
}

/// Expands `text` with the index analyzer into term specs.
fn expand_term(
    text: &str,
    fields: &'static [Field],
    required: bool,
    negated: bool,
    specs: &mut Vec<TermSpec>,
) {
    for_each_token(text, |term| {
        specs.push(TermSpec {
            term: term.to_owned(),
            fields,
            required,
            negated,
        });
    });
}

/// Converts a document id to an index into the in-memory vectors.
///
/// Document ids are validated against the document count by the segment
/// reader, so the conversion is lossless on every 32- or 64-bit target.
#[allow(clippy::cast_possible_truncation)] // u32 -> usize is lossless on 32/64-bit targets.
fn doc_index(doc_id: u32) -> usize {
    doc_id as usize
}

/// Builds the snippet of `doc_id` from the matched field, preferring the
/// snippet order among the fields that matched.
fn build_snippet(state: &AppState, doc_id: u32, field: Field, terms: &[String]) -> String {
    let raw = &state.raw_docs[doc_index(doc_id)];
    let value: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let text = field
        .extract(&value)
        .or_else(|| Field::Summary.extract(&value))
        .or_else(|| Field::BriefTitle.extract(&value))
        .unwrap_or_default();
    make_snippet(&text, terms, SNIPPET_MAX_CHARS)
}

/// Position of `field` in the snippet preference order.
fn snippet_priority(field: Field) -> usize {
    SNIPPET_ORDER
        .iter()
        .position(|candidate| *candidate == field)
        .unwrap_or(SNIPPET_ORDER.len())
}

/// Whether `doc_id` satisfies a structured filter.
fn filter_matches(state: &AppState, doc_id: u32, filter: &MetaFilter) -> bool {
    let meta = &state.docs[doc_index(doc_id)];
    let (matched, negated) = match filter {
        MetaFilter::Status { wanted, negated } => (
            meta.status
                .as_deref()
                .is_some_and(|status| status.eq_ignore_ascii_case(wanted)),
            *negated,
        ),
        MetaFilter::Phase { wanted, negated } => (
            meta.phase.as_deref().is_some_and(|phase| {
                phase
                    .to_ascii_lowercase()
                    .contains(&wanted.to_ascii_lowercase())
            }),
            *negated,
        ),
        MetaFilter::Country { wanted, negated } => {
            (country_matches(state, doc_id, wanted), *negated)
        }
    };
    matched != negated
}

/// Whether the record of `doc_id` lists `wanted` among its countries.
fn country_matches(state: &AppState, doc_id: u32, wanted: &str) -> bool {
    let raw = &state.raw_docs[doc_index(doc_id)];
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    value
        .get("countries")
        .and_then(Value::as_array)
        .is_some_and(|countries| {
            countries.iter().filter_map(Value::as_str).any(|country| {
                country
                    .to_ascii_lowercase()
                    .contains(&wanted.to_ascii_lowercase())
            })
        })
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty` reads better than comparing lengths in tests.
mod tests {
    use serde_json::json;

    use super::search;
    use crate::fixtures::{state_from_docs, test_state};

    #[test]
    fn ranking_is_deterministic_and_score_ordered() {
        let (_dir, state) = test_state();
        let first = search(&state, "breast cancer", 10).expect("search");
        let second = search(&state, "breast cancer", 10).expect("search");
        assert_eq!(first, second);
        assert_eq!(first.len(), 2);
        for pair in first.windows(2) {
            assert!(pair[0].score >= pair[1].score);
        }
    }

    #[test]
    fn ties_break_by_document_id() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "Breast cancer"}),
            json!({"nct_id": "NCT00000002", "brief_title": "Breast cancer"}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let results = search(&state, "breast", 10).expect("search");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].score, results[1].score);
        assert_eq!(results[0].nct_id, "NCT00000001");
    }

    #[test]
    fn explanation_contributions_sum_to_the_score() {
        let (_dir, state) = test_state();
        let results = search(&state, "breast cancer", 10).expect("search");
        assert!(!results.is_empty());
        for result in &results {
            let sum: f32 = result
                .explanation
                .terms
                .iter()
                .map(|term| term.contribution)
                .sum();
            assert!(
                (sum - result.score).abs() < 1e-4,
                "explanation {sum} vs score {}",
                result.score
            );
            assert!(result.snippet.contains("<mark>"), "{}", result.snippet);
        }
    }

    #[test]
    fn phrase_is_required_and_negation_excludes() {
        let (_dir, state) = test_state();
        let phrase = search(&state, "\"breast cancer\"", 10).expect("search");
        assert_eq!(phrase.len(), 2);
        let negated = search(&state, "breast -cancer", 10).expect("search");
        assert!(negated.is_empty());
    }

    #[test]
    fn structured_filters_match_metadata() {
        let (_dir, state) = test_state();
        let recruiting = search(&state, "breast status:recruiting", 10).expect("search");
        assert_eq!(recruiting.len(), 2);
        let completed = search(&state, "breast status:completed", 10).expect("search");
        assert!(completed.is_empty());
        let canada = search(&state, "diabetes country:canada", 10).expect("search");
        assert_eq!(canada.len(), 1);
        assert_eq!(canada[0].nct_id, "NCT00000002");
    }

    #[test]
    fn zero_k_returns_nothing() {
        let (_dir, state) = test_state();
        assert!(search(&state, "breast", 0).expect("search").is_empty());
    }
}
