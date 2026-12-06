//! Search over the on-disk index with per-term ranking explanations.
//!
//! Query terms come from the engine's query parser, then are re-normalized to
//! the index analyzer (the checkpoint-5 builder lowercases and splits on
//! non-alphanumerics). For every term the segment posting lists of all eight
//! field namespaces are merged into one document-frequency table, and a
//! BM25F-lite score is accumulated: one field set with weight `1.0` per field,
//! the Lucene IDF form and `k1 = 1.2`, `b = 0.75`. Quoted phrases are matched
//! exactly from the segment token positions (format v2) instead of being
//! treated as an AND of their terms; see [`exact_phrase_matches`]. The top `k`
//! documents keep the engine's deterministic tie-break: score descending, then
//! document id ascending.

// The public names repeat the module name (`search::SearchResult`), which is
// the crate API, so the module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use browspriv_engine::InMemoryIndex;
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
///
/// For a quoted phrase the entry reports the phrase as a unit: `term` is the
/// phrase terms joined by spaces, `idf` is the sum of the terms' IDF, and
/// `contribution` is the phrase score `pf * sum(idf(t))` (phrase frequency
/// times summed IDF, the engine formula from CP7), not a per-term BM25 sum.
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

/// One quoted phrase clause with two or more terms.
struct PhraseSpec {
    /// Index-normalized phrase terms, in order.
    terms: Vec<String>,
    /// Whether documents containing the exact phrase are excluded.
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

/// A structured filter over the index attribute columns.
///
/// The trial index stores age window, sex, status, phase, start date and
/// enrollment as columnar attributes per document; this filter keeps the
/// documents that match every set criterion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttributeFilter {
    /// Allowed recruitment status codes as a bitmask (`1 << code`); `None`
    /// accepts every status.
    pub status_mask: Option<u16>,
    /// Required phase bits, any of which must be set; `None` accepts every
    /// phase.
    pub phase_mask: Option<u16>,
    /// Patient age in days; a trial matches when its age window contains it
    /// (a missing bound is open).
    pub age_days: Option<u32>,
}

impl AttributeFilter {
    /// Whether `doc_id` satisfies every set criterion.
    #[must_use]
    pub fn matches(&self, attributes: &browspriv_indexer::Attributes, doc_id: u32) -> bool {
        let Some(row) = attributes.row(doc_id) else {
            return false;
        };
        if let Some(mask) = self.status_mask
            && mask & (1u16 << row.status) == 0
        {
            return false;
        }
        if let Some(mask) = self.phase_mask
            && row.phase & mask == 0
        {
            return false;
        }
        if let Some(age) = self.age_days
            && (row.age_min_days.is_some_and(|minimum| age < minimum)
                || row.age_max_days.is_some_and(|maximum| age > maximum))
        {
            return false;
        }
        true
    }
}

/// Where the attribute filter is applied during retrieval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    /// Apply the filter after posting collection and before scoring, so
    /// filtered documents are never scored or sorted.
    Pre,
    /// Score the whole collection, take the top [`POST_FILTER_POOL`], then
    /// filter.
    Post,
}

/// Number of documents the post-filter mode retrieves before filtering.
pub const POST_FILTER_POOL: usize = 1000;

/// Ranking output before result payloads are built.
struct Ranked {
    /// Candidate documents, best first.
    candidates: Vec<(u32, f32)>,
    /// Per-term contributions per document, in query order.
    explanations: HashMap<u32, Vec<TermExplanation>>,
    /// Best (highest-priority) matched field per document.
    matched_fields: HashMap<u32, Field>,
}

/// Runs `query` against the on-disk index and returns at most `k` results.
///
/// Free-text terms are scored BM25-style; quoted phrases are matched exactly
/// from token positions and scored as `pf * sum(idf)`; field filters act as
/// required terms; `-` clauses exclude documents. A phrase can only be proven
/// exact in fields that store positions (title, official title, summary and
/// eligibility text), so it matches there only; a one-term phrase is a plain
/// required term.
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn search(state: &AppState, query: &str, k: usize) -> Result<Vec<SearchResult>, SearchError> {
    let parsed = browspriv_engine::parse_query(query);
    let Ranked {
        candidates,
        mut explanations,
        matched_fields,
    } = rank_candidates(state, &parsed, k, None, POST_FILTER_POOL)?;

    let snippet_terms = snippet_terms(&parsed);
    let mut results = Vec::with_capacity(candidates.len());
    for (doc_id, score) in candidates {
        let index = doc_index(doc_id);
        let meta = &state.docs[index];
        let explanation = Explanation {
            terms: explanations.remove(&doc_id).unwrap_or_default(),
        };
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
            snippet: build_snippet(state, doc_id, field, &snippet_terms),
            score,
            explanation,
        });
    }
    Ok(results)
}

/// Ranks `query` and returns `(doc_id, score)` pairs, applying an attribute
/// filter in [`FilterMode::Pre`] or [`FilterMode::Post`] mode when given.
///
/// This is the measurement entry point for filter integration: it shares the
/// scoring path with [`search`] but skips the result payloads (snippets,
/// metadata, explanations).
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn rank(
    state: &AppState,
    query: &str,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
) -> Result<Vec<(u32, f32)>, SearchError> {
    rank_with_pool(state, query, k, attribute_filter, POST_FILTER_POOL)
}

/// Like [`rank`], with an explicit post-filter pool size.
///
/// [`FilterMode::Post`] retrieves the best `post_pool` documents before
/// filtering, so a smaller pool trades recall for a smaller sort.
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn rank_with_pool(
    state: &AppState,
    query: &str,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
    post_pool: usize,
) -> Result<Vec<(u32, f32)>, SearchError> {
    let parsed = browspriv_engine::parse_query(query);
    Ok(rank_candidates(state, &parsed, k, attribute_filter, post_pool)?.candidates)
}

/// Expands `parsed` and ranks its clauses, optionally filtering attributes.
fn rank_candidates(
    state: &AppState,
    parsed: &browspriv_engine::Query,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
    post_pool: usize,
) -> Result<Ranked, SearchError> {
    if k == 0 {
        return Ok(Ranked {
            candidates: Vec::new(),
            explanations: HashMap::new(),
            matched_fields: HashMap::new(),
        });
    }
    let mut specs: Vec<TermSpec> = Vec::new();
    let mut phrases: Vec<PhraseSpec> = Vec::new();
    let mut filters: Vec<MetaFilter> = Vec::new();

    for clause in &parsed.clauses {
        match clause {
            Clause::Term { term, negated } => {
                expand_term(term, &ALL_FIELDS, false, *negated, &mut specs);
            }
            Clause::Phrase { terms, negated, .. } => {
                let terms = normalize_phrase(terms);
                if terms.len() == 1 {
                    expand_term(&terms[0], &ALL_FIELDS, true, *negated, &mut specs);
                } else if !terms.is_empty() {
                    phrases.push(PhraseSpec {
                        terms,
                        negated: *negated,
                    });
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

    let pre_filter = match attribute_filter {
        Some((filter, FilterMode::Pre)) => Some(filter),
        _ => None,
    };
    let Scored {
        scores,
        explanations,
        matched_fields,
        required_sets,
        excluded,
    } = score_specs(state, &specs, &phrases, pre_filter)?;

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

    match attribute_filter {
        Some((filter, FilterMode::Post)) => {
            candidates.truncate(post_pool.max(k));
            candidates.retain(|(doc_id, _)| filter.matches(&state.attributes, *doc_id));
            candidates.truncate(k);
        }
        _ => candidates.truncate(k),
    }

    Ok(Ranked {
        candidates,
        explanations,
        matched_fields,
    })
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

/// Scores every expanded term and quoted phrase against the segments.
fn score_specs(
    state: &AppState,
    specs: &[TermSpec],
    phrases: &[PhraseSpec],
    pre_filter: Option<AttributeFilter>,
) -> Result<Scored, SearchError> {
    let mut scored = Scored {
        scores: HashMap::new(),
        explanations: HashMap::new(),
        matched_fields: HashMap::new(),
        required_sets: Vec::new(),
        excluded: BTreeSet::new(),
    };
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
            scored.excluded.extend(frequencies.keys().copied());
            continue;
        }
        if spec.required {
            scored
                .required_sets
                .push(frequencies.keys().copied().collect());
        }
        if frequencies.is_empty() || !seen_terms.insert(spec.term.clone()) {
            continue;
        }

        // IDF comes from the unfiltered document frequency, so pre- and
        // post-filtering rank with the same scoring function; the attribute
        // filter only decides which documents get scored.
        let idf = inverse_document_frequency(document_count, frequencies.len());
        for (doc_id, frequency) in frequencies {
            if pre_filter.is_some_and(|filter| !filter.matches(&state.attributes, doc_id)) {
                continue;
            }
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

            *scored.scores.entry(doc_id).or_insert(0.0) += contribution;
            scored
                .explanations
                .entry(doc_id)
                .or_default()
                .push(TermExplanation {
                    term: spec.term.clone(),
                    idf,
                    contribution,
                });
            if let Some(field) = field_hits.get(&doc_id) {
                scored
                    .matched_fields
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

    score_phrases(state, phrases, document_count, &mut scored, pre_filter)?;
    Ok(scored)
}

/// Folds exact phrase matches into the accumulated scoring state.
fn score_phrases(
    state: &AppState,
    phrases: &[PhraseSpec],
    document_count: f32,
    scored: &mut Scored,
    pre_filter: Option<AttributeFilter>,
) -> Result<(), SearchError> {
    for phrase in phrases {
        let hits = exact_phrase_matches(state, &phrase.terms)?;
        if phrase.negated {
            scored.excluded.extend(hits.keys().copied());
            continue;
        }
        scored.required_sets.push(hits.keys().copied().collect());
        if hits.is_empty() {
            continue;
        }

        let mut idf_sum = 0.0;
        for term in &phrase.terms {
            let frequencies = merged_frequencies(state, term, &ALL_FIELDS)?;
            idf_sum += inverse_document_frequency(document_count, frequencies.len());
        }

        for (doc_id, hit) in hits {
            if pre_filter.is_some_and(|filter| !filter.matches(&state.attributes, doc_id)) {
                continue;
            }
            #[allow(clippy::cast_precision_loss)] // Phrase counts stay far below 2^24.
            let contribution = hit.count as f32 * idf_sum;
            *scored.scores.entry(doc_id).or_insert(0.0) += contribution;
            scored
                .explanations
                .entry(doc_id)
                .or_default()
                .push(TermExplanation {
                    term: phrase.terms.join(" "),
                    idf: idf_sum,
                    contribution,
                });
            scored
                .matched_fields
                .entry(doc_id)
                .and_modify(|current| {
                    if snippet_priority(hit.field) < snippet_priority(*current) {
                        *current = hit.field;
                    }
                })
                .or_insert(hit.field);
        }
    }
    Ok(())
}

/// Lucene IDF form shared by the term and phrase scorers.
fn inverse_document_frequency(document_count: f32, document_frequency: usize) -> f32 {
    if document_frequency == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)] // Posting counts stay far below 2^24.
    let document_frequency = document_frequency as f32;
    (1.0 + (document_count - document_frequency + 0.5) / (document_frequency + 0.5)).ln()
}

/// Merges the posting lists of `term` over `fields` across all segments.
fn merged_frequencies(
    state: &AppState,
    term: &str,
    fields: &[Field],
) -> Result<BTreeMap<u32, u32>, SearchError> {
    let mut frequencies: BTreeMap<u32, u32> = BTreeMap::new();
    for segment in &state.segments {
        for field in fields {
            for (doc_id, frequency) in segment.postings(&field.term_key(term))? {
                *frequencies.entry(doc_id).or_insert(0) += frequency;
            }
        }
    }
    Ok(frequencies)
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

/// Exact phrase occurrences of one document.
struct PhraseHit {
    /// Number of phrase occurrences in the document.
    count: u32,
    /// Highest-priority field the phrase occurred in.
    field: Field,
}

/// Re-normalizes parser phrase terms with the index analyzer.
///
/// The parser tokenizes with the engine tokenizer; the index was built with
/// [`for_each_token`], so each parser term is split again and the flattened
/// sequence is what adjacency is checked on.
fn normalize_phrase(terms: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for term in terms {
        for_each_token(term, |token| normalized.push(token.to_owned()));
    }
    normalized
}

/// Query tokens used for snippet highlighting.
///
/// Phrase entries in the explanation name the whole phrase, but a snippet
/// highlights token by token, so the individual terms of every positive
/// clause are collected here.
fn snippet_terms(query: &browspriv_engine::Query) -> Vec<String> {
    let mut terms = Vec::new();
    for clause in &query.clauses {
        match clause {
            Clause::Term {
                term,
                negated: false,
            }
            | Clause::Filter {
                value: term,
                negated: false,
                ..
            } => for_each_token(term, |token| terms.push(token.to_owned())),
            Clause::Phrase {
                terms: phrase,
                negated: false,
                ..
            } => terms.extend(normalize_phrase(phrase)),
            _ => {}
        }
    }
    terms
}

/// Exact phrase occurrences per document, from the segment position lists.
///
/// Only fields that store positions can prove adjacency, so the phrase is
/// matched in those fields (see [`Field::stores_positions`]); positions are
/// field-local, so a phrase never matches across fields. For every document
/// that contains all phrase terms in one field, the stored positions are laid
/// out as synthetic text (one token per position, filler tokens for the gaps)
/// and the engine's reference matcher
/// [`InMemoryIndex::phrase_matches`] verifies `pos + 1`, `pos + 2`, ... in
/// term order. Gaps longer than the phrase are clamped: no phrase can span
/// them, so clamping only shortens the text and never changes a match.
fn exact_phrase_matches(
    state: &AppState,
    terms: &[String],
) -> Result<BTreeMap<u32, PhraseHit>, SearchError> {
    let mut index = InMemoryIndex::new();
    let mut owners: Vec<(u32, Field)> = Vec::new();
    let span = u32::try_from(terms.len()).unwrap_or(u32::MAX);
    let filler = filler_token(terms);

    for field in ALL_FIELDS
        .into_iter()
        .filter(|field| field.stores_positions())
    {
        let mut per_term: Vec<BTreeMap<u32, Vec<u32>>> = vec![BTreeMap::new(); terms.len()];
        for (slot, term) in terms.iter().enumerate() {
            let key = field.term_key(term);
            for segment in &state.segments {
                for (doc_id, mut positions) in segment.postings_with_positions(&key)? {
                    per_term[slot]
                        .entry(doc_id)
                        .or_default()
                        .append(&mut positions);
                }
            }
        }
        if per_term.iter().any(BTreeMap::is_empty) {
            continue;
        }

        let candidates: Vec<u32> = per_term[0]
            .keys()
            .copied()
            .filter(|doc_id| {
                per_term
                    .iter()
                    .all(|positions| positions.contains_key(doc_id))
            })
            .collect();
        for doc_id in candidates {
            let mut at: BTreeMap<u32, usize> = BTreeMap::new();
            for (slot, positions) in per_term.iter().enumerate() {
                if let Some(list) = positions.get(&doc_id) {
                    for &position in list {
                        at.insert(position, slot);
                    }
                }
            }

            let mut text = String::new();
            let mut previous: Option<u32> = None;
            for (&position, &slot) in &at {
                if let Some(previous) = previous {
                    let gap = (position - previous - 1).min(span);
                    for _ in 0..gap {
                        text.push(' ');
                        text.push_str(&filler);
                    }
                }
                text.push(' ');
                text.push_str(&terms[slot]);
                previous = Some(position);
            }

            let synthetic = u32::try_from(owners.len()).expect("synthetic document ids fit in u32");
            index.add_document(synthetic, &text);
            owners.push((doc_id, field));
        }
    }

    let mut hits: BTreeMap<u32, PhraseHit> = BTreeMap::new();
    for (synthetic, count) in index.phrase_matches(terms) {
        let Ok(index) = usize::try_from(synthetic) else {
            continue;
        };
        let Some(&(doc_id, field)) = owners.get(index) else {
            continue;
        };
        let hit = hits.entry(doc_id).or_insert(PhraseHit { count: 0, field });
        hit.count += count;
        if snippet_priority(field) < snippet_priority(hit.field) {
            hit.field = field;
        }
    }
    Ok(hits)
}

/// A token that is not one of `terms`, used to fill position gaps.
fn filler_token(terms: &[String]) -> String {
    let mut filler = String::from("x");
    while terms.contains(&filler) {
        filler.push('x');
    }
    filler
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty` reads better than comparing lengths in tests.
mod tests {
    use serde_json::json;

    use super::{AttributeFilter, FilterMode, rank, search};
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
    fn phrase_matches_adjacent_terms_only() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "Breast cancer screening"}),
            json!({"nct_id": "NCT00000002", "brief_title": "Breast tissue cancer"}),
        ];
        let (_dir, state) = state_from_docs(&docs);

        let phrase = search(&state, "\"breast cancer\"", 10).expect("search");
        assert_eq!(phrase.len(), 1);
        assert_eq!(phrase[0].nct_id, "NCT00000001");

        let plain = search(&state, "breast cancer", 10).expect("search");
        assert_eq!(plain.len(), 2, "an unquoted query is still an AND of terms");
    }

    #[test]
    fn phrase_does_not_match_across_fields() {
        let docs = vec![json!({
            "nct_id": "NCT00000001",
            "brief_title": "Breast",
            "summary": "Cancer",
        })];
        let (_dir, state) = state_from_docs(&docs);
        assert!(
            search(&state, "\"breast cancer\"", 10)
                .expect("search")
                .is_empty()
        );
    }

    #[test]
    fn phrase_explanation_reports_the_phrase_score() {
        let docs = vec![json!({"nct_id": "NCT00000001", "brief_title": "Breast cancer screening"})];
        let (_dir, state) = state_from_docs(&docs);
        let results = search(&state, "\"breast cancer\"", 10).expect("search");
        assert_eq!(results.len(), 1);
        let explanation = &results[0].explanation;
        assert_eq!(explanation.terms.len(), 1);
        assert_eq!(explanation.terms[0].term, "breast cancer");
        assert!(explanation.terms[0].idf > 0.0);
        assert!(
            (explanation.terms[0].contribution - results[0].score).abs() < 1e-4,
            "phrase contribution {} vs score {}",
            explanation.terms[0].contribution,
            results[0].score
        );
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

    #[test]
    fn attribute_filter_checks_status_phase_and_age() {
        use browspriv_indexer::attributes::{PHASE_2, STATUS_RECRUITING};

        let (_dir, state) = test_state();
        let recruiting = AttributeFilter {
            status_mask: Some(1 << STATUS_RECRUITING),
            ..AttributeFilter::default()
        };
        assert!(recruiting.matches(&state.attributes, 0));
        assert!(!recruiting.matches(&state.attributes, 1));
        assert!(recruiting.matches(&state.attributes, 2));
        assert!(!recruiting.matches(&state.attributes, 99), "out of range");

        let phase2 = AttributeFilter {
            phase_mask: Some(PHASE_2),
            ..AttributeFilter::default()
        };
        assert!(phase2.matches(&state.attributes, 0));
        assert!(!phase2.matches(&state.attributes, 1));

        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "young", "min_age": 18 * 365}),
            json!({"nct_id": "NCT00000002", "brief_title": "old", "min_age": 65 * 365, "max_age": 80 * 365}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let age_40 = AttributeFilter {
            age_days: Some(40 * 365),
            ..AttributeFilter::default()
        };
        assert!(age_40.matches(&state.attributes, 0));
        assert!(!age_40.matches(&state.attributes, 1));
        let age_70 = AttributeFilter {
            age_days: Some(70 * 365),
            ..AttributeFilter::default()
        };
        assert!(age_70.matches(&state.attributes, 0), "missing max is open");
        assert!(age_70.matches(&state.attributes, 1));
        let age_10 = AttributeFilter {
            age_days: Some(10 * 365),
            ..AttributeFilter::default()
        };
        assert!(!age_10.matches(&state.attributes, 0));
    }

    #[test]
    fn pre_and_post_attribute_filters_agree_on_a_small_corpus() {
        use browspriv_indexer::attributes::STATUS_RECRUITING;

        let (_dir, state) = test_state();
        let filter = AttributeFilter {
            status_mask: Some(1 << STATUS_RECRUITING),
            phase_mask: None,
            age_days: None,
        };
        for query in ["breast cancer", "diabetes", "breast"] {
            let pre = rank(&state, query, 10, Some((filter, FilterMode::Pre))).expect("rank");
            let post = rank(&state, query, 10, Some((filter, FilterMode::Post))).expect("rank");
            assert_eq!(pre, post, "query {query}");
            for (doc_id, _) in &pre {
                assert!(filter.matches(&state.attributes, *doc_id));
            }
        }
        let unfiltered = rank(&state, "diabetes", 10, None).expect("rank");
        let filtered =
            rank(&state, "diabetes", 10, Some((filter, FilterMode::Post))).expect("rank");
        assert_eq!(unfiltered.len(), 1, "the completed diabetes trial matches");
        assert!(filtered.is_empty(), "but it is not recruiting");
    }
}
