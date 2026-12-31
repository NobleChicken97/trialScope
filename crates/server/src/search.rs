//! Search over the on-disk index with per-term ranking explanations.
//!
//! This module is the served half of the engine's one retrieval path. It
//! parses and plans the query, expands clauses and concept terms into the
//! engine's [`QueryPlan`], and runs [`retrieve_parallel`] over a [`SegmentIndex`]
//! borrowed from the request's `Arc<AppState>` snapshot. Scoring, pruning and
//! the block-at-a-time cursor live in the engine
//! (`browspriv_engine::bm25f_retriever`); planning, attribute and metadata
//! filters, explanations, snippets, the query cache and the swap stay here.
//! The offline evaluator scores the same `Bm25f` formula through the same
//! engine over an in-memory [`browspriv_engine::InMemoryIndex`], so served and
//! evaluated ranking are one path (`crates/server/tests/http_relevance.rs`).
//!
//! BM25F: each field saturates independently with its own length norm and is
//! scaled by its configured weight (see [`crate::ranking`]), the IDF is shared
//! across fields (a document counts once even when the term occurs in
//! several), and `k1 = 1.2`, `b = 0.75`. Quoted phrases are matched exactly
//! from field-local token positions and scored as `occurrences * sum(idf)`;
//! a phrase is required and reports the field with the highest snippet
//! priority. The top `k` documents keep the engine's deterministic tie-break:
//! score descending, then document id ascending. When a request enables
//! reranking, the top candidates are rescored by the learned reranker (see
//! [`rerank_candidates`]) and ordered by its score instead, and
//! [`sort_results`] can reorder the returned pool by a document attribute.

// The public names repeat the module name (`search::SearchResult`), which is
// the crate API, so the module-name prefix is intentional.
#![allow(clippy::module_name_repetitions)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

use browspriv_engine::bm25::Bm25Params;
use browspriv_engine::bm25f_retriever::{
    PhraseQuery, QueryPlan, RetrievalStats, RetrieverConfig, TermQuery, retrieve_parallel,
};
use browspriv_engine::planning::{self, DropReason, TermPlan, TermPolicy};
use browspriv_engine::query::{Clause, Field as QueryField};
use browspriv_engine::segment_index::SegmentIndex;
use browspriv_engine::source::{SourceError, TermContribution};
use browspriv_engine::{ConceptDictionary, EXACT_WEIGHT, rerank};
use browspriv_indexer::SegmentError;
use browspriv_indexer::fields::{FIELD_COUNT, Field};
use browspriv_indexer::for_each_token;
use serde::Serialize;
use serde_json::Value;

use crate::brief::ResultBrief;
use crate::ranking::RankingConfig;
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

/// Default directory of the compressed concept dictionaries.
pub const DEFAULT_ONTOLOGY_DIR: &str = "data/ontologies";

/// Dictionary files loaded from [`DEFAULT_ONTOLOGY_DIR`], in order.
const ONTOLOGY_FILES: [&str; 2] = ["mesh_terms.tsv.zst", "rxnorm_terms.tsv.zst"];

/// [`EXPAND`] value: read the environment on first use.
const EXPAND_UNSET: u8 = 0;

/// [`EXPAND`] value: expansion disabled.
const EXPAND_OFF: u8 = 1;

/// [`EXPAND`] value: expansion enabled.
const EXPAND_ON: u8 = 2;

/// Process-wide concept-expansion switch.
///
/// The binary sets it from `--expand on|off`; when unset, [`expand_enabled`]
/// reads `BROWS_PRIV_EXPAND` once (`1`/`on`/`true`, default off).
static EXPAND: AtomicU8 = AtomicU8::new(EXPAND_UNSET);

/// Concept dictionary shared by every request, loaded on first use.
static DICTIONARY: OnceLock<Option<ConceptDictionary>> = OnceLock::new();

/// One term's contribution to one document's score in one field.
///
/// A free-text term produces one entry per field it occurs in (fields with
/// weight `0` produce none), so the entries for a document sum to its score
/// contribution for that term. For a quoted phrase the entry reports the
/// phrase as a unit: `term` is the phrase terms joined by spaces, `field` is
/// the best field the phrase matched in, `tf` is the number of occurrences,
/// `idf` is the sum of the terms' IDF, and `contribution` is the phrase score
/// `pf * sum(idf(t))` (phrase frequency times summed IDF, the engine formula
/// from CP7), not a per-term BM25 sum.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TermExplanation {
    /// The normalized query term (phrase terms joined by spaces for a phrase).
    pub term: String,
    /// Indexed field the contribution was scored in.
    pub field: String,
    /// Inverse document frequency of the term over the whole index.
    pub idf: f32,
    /// Term frequency in `field` (phrase occurrences for a phrase entry).
    pub tf: u32,
    /// Weighted BM25F contribution of the term in this field.
    pub contribution: f32,
    /// Query weight of the term: `1.0` for query terms, `0.5` for concept
    /// expansions.
    pub weight: f32,
}

/// The ranking explanation of one result.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Explanation {
    /// Per-term contributions, in query order.
    pub terms: Vec<TermExplanation>,
    /// Reranker score and its strongest feature contributions; present only
    /// when the request enabled `rerank` and a model was loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reranker: Option<RerankerExplanation>,
}

/// One feature's share of a reranker score.
///
/// `contribution` is the path-dependent mean-difference value of the feature
/// (see [`browspriv_engine::rerank`]): the contributions plus the model's base
/// value add up to [`RerankerExplanation::score`]. `value` is the feature
/// input itself, so a large contribution from a small value reads as a steep
/// split.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RerankerFeature {
    /// Feature name from the serving contract (`bm25_score`, ...).
    pub name: String,
    /// Feature value of this candidate.
    pub value: f32,
    /// Signed contribution of the feature to the score.
    pub contribution: f32,
}

/// Reranker output for one result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RerankerExplanation {
    /// Raw `LambdaMART` score (the leaf sum).
    pub score: f32,
    /// Strongest feature contributions, by absolute value, capped at
    /// [`TOP_FEATURES`].
    pub top_features: Vec<RerankerFeature>,
}

/// Number of feature contributions reported per reranked result.
pub const TOP_FEATURES: usize = 5;

/// A proximity constraint: a reference point plus an optional radius.
///
/// Stored as raw `f64` bits so the filter is `Eq`/`Hash` and can be part of
/// the query-cache key (`-0.0` and `0.0` then cache separately, which is
/// harmless: both keys hold identical result sets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GeoFilter {
    /// Latitude as `f64` bits.
    lat: u64,
    /// Longitude as `f64` bits.
    lon: u64,
    /// Radius in kilometres as `f64` bits, when one was requested.
    radius: Option<u64>,
}

impl GeoFilter {
    /// Builds a proximity filter from a reference point and optional radius.
    #[must_use]
    pub fn new(lat: f64, lon: f64, radius_km: Option<f64>) -> Self {
        Self {
            lat: lat.to_bits(),
            lon: lon.to_bits(),
            radius: radius_km.map(f64::to_bits),
        }
    }

    /// Reference latitude in degrees.
    #[must_use]
    pub fn lat(self) -> f64 {
        f64::from_bits(self.lat)
    }

    /// Reference longitude in degrees.
    #[must_use]
    pub fn lon(self) -> f64 {
        f64::from_bits(self.lon)
    }

    /// Radius in kilometres, when one was requested.
    #[must_use]
    pub fn radius_km(self) -> Option<f64> {
        self.radius.map(f64::from_bits)
    }
}

/// Mean Earth radius used by [`haversine_km`], in kilometres.
pub const EARTH_RADIUS_KM: f64 = 6371.0;

/// Great-circle distance in kilometres between two points given in degrees.
///
/// The haversine form is antimeridian-safe: `sin²(Δlon/2)` wraps, so the
/// short way across ±180° longitude is measured.
#[must_use]
pub fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let lat1 = lat1.to_radians();
    let lat2 = lat2.to_radians();
    let dlat = lat2 - lat1;
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0
        * a.clamp(0.0, 1.0)
            .sqrt()
            .atan2((1.0 - a.clamp(0.0, 1.0)).sqrt());
    EARTH_RADIUS_KM * c
}

/// Rounds a distance to one decimal place for reporting (`distance_km`).
fn round_distance_km(distance: f64) -> f64 {
    (distance * 10.0).round() / 10.0
}

/// Search switches that change the retrieved and returned result set.
///
/// The defaults reproduce the plain BM25F search: no reranking and the
/// process-wide concept-expansion default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SearchOptions {
    /// Rescore the top candidates with the loaded reranker and order by its
    /// score.
    pub rerank: bool,
    /// Per-request concept-expansion override; `None` keeps the process-wide
    /// default (`--expand` / `BROWS_PRIV_EXPAND`).
    pub expand: Option<bool>,
    /// Proximity constraint; `None` disables geo filtering and distances.
    pub geo: Option<GeoFilter>,
}

/// Order applied to the returned result pool.
///
/// The retrieval step has already selected the top `k` documents by
/// relevance, so these orders reorder that pool only: they are not a
/// full-corpus sort and cannot pull in a document outside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SortOrder {
    /// BM25F (or reranker) order.
    #[default]
    Relevance,
    /// Start date, most recent first; missing dates last.
    StartDate,
    /// Target enrollment, largest first; missing values last.
    Enrollment,
    /// Nearest-site distance from the requested reference point, smallest
    /// first; results without a distance last. Ties break by score
    /// descending, then NCT id ascending.
    Distance,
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
    /// Structured result-card fields, or null when the stored record cannot
    /// be read.
    pub brief: Option<ResultBrief>,
    /// Final ranking score: BM25F, or the reranker score when `rerank` is on.
    pub score: f32,
    /// Distance in kilometres to the trial's nearest geo-complete site,
    /// rounded to one decimal. Present only when the request gave a
    /// reference point (`lat`/`lon`) and the record has a location with
    /// both coordinates; omitted from JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_km: Option<f64>,
    /// Per-term ranking explanation.
    pub explanation: Explanation,
}

/// Errors raised while searching.
#[derive(Debug)]
pub enum SearchError {
    /// A segment posting list could not be decoded.
    Segment(SegmentError),
    /// The segment view over the index could not be built or read.
    Source(String),
    /// The reranker model could not score a candidate (a model/serving
    /// contract violation; the model is validated when it is loaded).
    Rerank(rerank::RerankError),
    /// The query has no positive free-text term or phrase: filters and
    /// negations alone cannot retrieve candidates. The HTTP handler maps this
    /// to 400.
    InvalidQuery(String),
}

/// Message returned when a query has no positive free-text term or phrase.
pub const MISSING_TEXT_MESSAGE: &str = "q must include a free-text term or phrase; status:, phase:, country:, city: and state: filters and -negations only narrow results";

impl fmt::Display for SearchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Segment(error) => write!(formatter, "segment error: {error}"),
            Self::Source(message) => write!(formatter, "index source error: {message}"),
            Self::Rerank(error) => write!(formatter, "reranker error: {error}"),
            Self::InvalidQuery(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for SearchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Segment(error) => Some(error),
            Self::Source(_) | Self::InvalidQuery(_) => None,
            Self::Rerank(error) => Some(error),
        }
    }
}

impl From<rerank::RerankError> for SearchError {
    fn from(error: rerank::RerankError) -> Self {
        Self::Rerank(error)
    }
}

impl From<SegmentError> for SearchError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}

impl From<SourceError> for SearchError {
    fn from(error: SourceError) -> Self {
        match error {
            SourceError::Segment(error) => Self::Segment(error),
            SourceError::Decode(message) => Self::Source(message),
        }
    }
}

/// One expanded query term and how it constrains the result set.
#[derive(Debug)]
struct TermSpec {
    /// Index-normalized term.
    term: String,
    /// Field namespaces the term may match in.
    fields: &'static [Field],
    /// Whether documents must contain the term.
    required: bool,
    /// Whether documents containing the term are excluded.
    negated: bool,
    /// Query weight of the term: `1.0` for query terms, `0.5` for concept
    /// expansions.
    weight: f32,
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
    /// City, matched case-insensitively against any location's city.
    City {
        /// City value from the query.
        wanted: String,
        /// Whether the filter is negated.
        negated: bool,
    },
    /// State or province, matched case-insensitively against any
    /// location's state.
    State {
        /// State value from the query.
        wanted: String,
        /// Whether the filter is negated.
        negated: bool,
    },
}

/// Sex requested by the searcher.
///
/// The registry records a trial's sex eligibility as female only, male only,
/// both (`ALL`) or nothing (absent or unrecognized). The matching rule is:
///
/// - a trial that accepts both sexes, or records no sex restriction, is open
///   to every searcher;
/// - a trial restricted to one sex accepts that sex and no other;
/// - [`SexFilter::Other`] therefore matches only the open trials, because no
///   registry code represents a non-binary restriction;
/// - [`SexFilter::All`] places no restriction at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SexFilter {
    /// The searcher is female.
    Female,
    /// The searcher is male.
    Male,
    /// The searcher is neither female nor male.
    Other,
    /// No sex restriction.
    All,
}

impl SexFilter {
    /// Whether a trial whose sex code is `trial_sex` accepts this searcher.
    #[must_use]
    pub fn matches(self, trial_sex: u8) -> bool {
        use browspriv_indexer::attributes::{SEX_ALL, SEX_FEMALE, SEX_MALE, SEX_UNKNOWN};
        match self {
            Self::All => true,
            Self::Female => matches!(trial_sex, SEX_ALL | SEX_UNKNOWN | SEX_FEMALE),
            Self::Male => matches!(trial_sex, SEX_ALL | SEX_UNKNOWN | SEX_MALE),
            Self::Other => matches!(trial_sex, SEX_ALL | SEX_UNKNOWN),
        }
    }
}

/// A structured filter over the index attribute columns.
///
/// The trial index stores age window, sex, status, phase, start date and
/// enrollment as columnar attributes per document; this filter keeps the
/// documents that match every set criterion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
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
    /// Requested sex; `None` accepts every trial.
    pub sex: Option<SexFilter>,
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
        if let Some(sex) = self.sex
            && !sex.matches(row.sex)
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
/// Environment variable that turns per-query stage timings on.
///
/// Off by default. When set to `1` (or `on`/`true`/`yes`), every search emits
/// one structured JSON line with the time spent in each retrieval stage. The
/// line never contains query text or profile text (see `docs/privacy.md`).
const STAGE_TIMINGS_ENV: &str = "BROWS_PRIV_STAGE_TIMINGS";

/// Environment variable that turns the query planner off (`on`/`off`).
///
/// The planner is on by default; `off` exists to measure the baseline without
/// changing the binary (stage-0 A/B measurement).
const QUERY_PLANNER_ENV: &str = "BROWS_PRIV_QUERY_PLANNER";

/// Environment variable overriding [`browspriv_engine::planning::DEFAULT_MAX_DF_FRACTION`].
const MAX_DF_FRACTION_ENV: &str = "BROWS_PRIV_MAX_DF_FRACTION";

/// Whether stage timings are enabled for this process.
fn stage_timings_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var(STAGE_TIMINGS_ENV).is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "on" | "true" | "yes"
            )
        })
    })
}

/// Query planner policy for this process.
fn planner_policy() -> TermPolicy {
    static POLICY: OnceLock<TermPolicy> = OnceLock::new();
    *POLICY.get_or_init(|| {
        let mut policy = TermPolicy::default();
        if std::env::var(QUERY_PLANNER_ENV)
            .is_ok_and(|value| value.trim().eq_ignore_ascii_case("off"))
        {
            policy = TermPolicy::NONE;
        }
        if let Some(fraction) = std::env::var(MAX_DF_FRACTION_ENV)
            .ok()
            .and_then(|value| value.trim().parse::<f32>().ok())
        {
            policy.max_df_fraction = fraction;
        }
        policy
    })
}

/// Milliseconds-to-nanoseconds conversion for one elapsed stage.
fn elapsed_ns(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

/// Per-query stage timings and posting counters.
///
/// Only emitted when [`STAGE_TIMINGS_ENV`] is set, but the [`Instant`] calls
/// are cheap enough to run unconditionally. The counters carry no term text:
/// the emitted line is aggregate-only.
#[derive(Debug, Default)]
struct StageTimings {
    /// Whether the line is emitted at the end of the request.
    enabled: bool,
    /// Query parsing.
    parse_ns: u64,
    /// Query planning (dictionary lookups, no posting decode).
    plan_ns: u64,
    /// Expanding clauses into term specs and phrases.
    expand_ns: u64,
    /// Decoding posting blocks from the segments (a subset of `df_ns` and
    /// `score_ns`, not a disjoint stage).
    decode_ns: u64,
    /// Merging per-segment posting lists. Always zero since stage 2: the
    /// block cursor reads field lists in place and never merges vectors.
    merge_ns: u64,
    /// Building required/excluded sets and cursors, including exact
    /// document-frequency scans and the first block decoded per cursor.
    df_ns: u64,
    /// The Block-Max WAND top-k loop, pre-filters and explanations included.
    score_ns: u64,
    /// Post-filter pass over the ranked pool.
    post_filter_ns: u64,
    /// Snippet generation and result assembly.
    snippet_ns: u64,
    /// Postings decoded from the segments, across fields and segments.
    postings: u64,
    /// Distinct term cursors scored.
    terms: u64,
    /// Phrase cursors scored.
    phrases: u64,
    /// Posting blocks decoded.
    blocks: u64,
    /// Documents whose full score was computed.
    docs_scored: u64,
    /// Exact document-frequency scans (cache misses).
    df_scans: u64,
    /// Document-frequency cache hits.
    df_hits: u64,
    /// Explanation build time (a subset of `score_us`).
    explain_ns: u64,
    /// Distinct terms dropped as stopwords.
    dropped_stopwords: u64,
    /// Distinct terms dropped by the document-frequency cap.
    dropped_high_df: u64,
    /// Whether the never-empty fallback kept every planned term.
    planner_fallback: bool,
    /// Whole-request wall time, set just before emission.
    total_ns: u64,
}

impl StageTimings {
    /// Timings for one request, enabled according to the environment.
    fn new() -> Self {
        Self {
            enabled: stage_timings_enabled(),
            ..Self::default()
        }
    }

    /// Emits the single structured line; a no-op when timings are disabled.
    fn emit(&self, k: usize, hits: usize) {
        if !self.enabled {
            return;
        }
        let event = crate::logging::LogEvent::info("search_stage_timings")
            .field_u64("k", u64::try_from(k).unwrap_or(u64::MAX))
            .field_u64("hits", u64::try_from(hits).unwrap_or(u64::MAX))
            .field_u64("parse_us", self.parse_ns / 1_000)
            .field_u64("plan_us", self.plan_ns / 1_000)
            .field_u64("expand_us", self.expand_ns / 1_000)
            .field_u64("decode_us", self.decode_ns / 1_000)
            .field_u64("merge_us", self.merge_ns / 1_000)
            .field_u64("df_us", self.df_ns / 1_000)
            .field_u64("score_us", self.score_ns / 1_000)
            .field_u64("post_filter_us", self.post_filter_ns / 1_000)
            .field_u64("snippet_us", self.snippet_ns / 1_000)
            .field_u64("total_us", self.total_ns / 1_000)
            .field_u64("explain_us", self.explain_ns / 1_000)
            .field_u64("postings", self.postings)
            .field_u64("blocks", self.blocks)
            .field_u64("docs_scored", self.docs_scored)
            .field_u64("df_scans", self.df_scans)
            .field_u64("df_hits", self.df_hits)
            .field_u64("terms", self.terms)
            .field_u64("phrases", self.phrases)
            .field_u64("dropped_stopwords", self.dropped_stopwords)
            .field_u64("dropped_high_df", self.dropped_high_df)
            .field_u64("planner_fallback", u64::from(self.planner_fallback));
        eprintln!("{}", event.to_json());
    }
}

/// A query's retrieval result plus its stage timings.
struct Ranked {
    /// Candidate documents, best first.
    candidates: Vec<(u32, f32)>,
    /// Per-term contributions per document, in query order.
    explanations: HashMap<u32, Vec<TermExplanation>>,
    /// Best (highest-priority) matched field per document.
    matched_fields: HashMap<u32, Field>,
    /// Stage timings and posting counters for this retrieval.
    timings: StageTimings,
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
    search_with_filter(state, query, k, None)
}

/// Like [`search`], keeping only documents that satisfy `attribute_filter`.
///
/// The filter is applied in [`FilterMode::Pre`] by the caller (`Pre` is the
/// default: it is 1.7-2.1x faster than [`FilterMode::Post`] on the benchmark
/// corpus, see `filter_bench`), but both modes are accepted for measurement.
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn search_with_filter(
    state: &AppState,
    query: &str,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
) -> Result<Vec<SearchResult>, SearchError> {
    search_with_options(state, query, k, attribute_filter, SearchOptions::default())
}

/// Like [`search_with_filter`], with the rerank and expansion switches of
/// [`SearchOptions`].
///
/// With `rerank` enabled and a model loaded, the top
/// [`AppState::rerank_top_n`] BM25F candidates are rescored by the reranker,
/// ordered by its score (ties by document id) and cut to `k`; each result's
/// explanation then carries the reranker score and its strongest feature
/// contributions. Without a loaded model the option is ignored (the HTTP
/// route rejects `rerank=on` with a 400 instead).
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed or the
/// reranker cannot score a candidate.
pub fn search_with_options(
    state: &AppState,
    query: &str,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
    options: SearchOptions,
) -> Result<Vec<SearchResult>, SearchError> {
    let started = Instant::now();
    let parse_start = Instant::now();
    let parsed = browspriv_engine::parse_query(query);
    let parse_ns = elapsed_ns(parse_start);
    let rerank_model = if options.rerank {
        state.reranker.as_deref()
    } else {
        None
    };
    let pool = if rerank_model.is_some() {
        k.max(state.rerank_top_n)
    } else {
        k
    };
    let Ranked {
        candidates,
        mut explanations,
        matched_fields,
        mut timings,
    } = rank_candidates(
        state,
        &parsed,
        pool,
        attribute_filter,
        POST_FILTER_POOL,
        &state.ranking,
        expand_dictionary_with(options.expand),
        options.geo,
    )?;
    timings.parse_ns = parse_ns;

    let (candidates, reranked) = match rerank_model {
        Some(model) => {
            let terms = query_terms(query);
            rerank_candidates(state, &candidates, &explanations, &terms, model, k)?
        }
        None => (
            candidates.into_iter().take(k).collect::<Vec<_>>(),
            HashMap::new(),
        ),
    };

    let snippet_start = Instant::now();
    let snippet_terms = snippet_terms(&parsed);
    let mut results = Vec::with_capacity(candidates.len());
    for (doc_id, score) in candidates {
        let index = doc_index(doc_id);
        let meta = &state.docs[index];
        let explanation = Explanation {
            terms: explanations.remove(&doc_id).unwrap_or_default(),
            reranker: reranked.get(&doc_id).cloned(),
        };
        let field = matched_fields
            .get(&doc_id)
            .copied()
            .unwrap_or(Field::Summary);
        let raw = state.record_by_id(doc_id).ok().flatten();
        let value = raw
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let (snippet, brief) = match &value {
            Some(value) => (
                build_snippet_from_value(value, field, &snippet_terms),
                Some(ResultBrief::from_record(value).with_rules(state.rules.get(&meta.nct_id))),
            ),
            None => (String::new(), None),
        };
        let distance_km = options
            .geo
            .zip(value.as_ref())
            .and_then(|(geo, value)| nearest_distance_km(value, geo.lat(), geo.lon()))
            .map(round_distance_km);
        results.push(SearchResult {
            nct_id: meta.nct_id.clone(),
            title: meta.brief_title.clone().unwrap_or_default(),
            status: meta.status.clone(),
            phase: meta.phase.clone(),
            conditions: meta.conditions.clone(),
            snippet,
            brief,
            score,
            distance_km,
            explanation,
        });
    }
    timings.snippet_ns = elapsed_ns(snippet_start);
    timings.total_ns = elapsed_ns(started);
    let hits = results.len();
    timings.emit(k, hits);
    Ok(results)
}

/// Reranked candidates in final order plus the reranker explanation per
/// kept document.
type RerankedPool = (Vec<(u32, f32)>, HashMap<u32, RerankerExplanation>);

/// Rescores the candidate pool with `model` and keeps the best `k`.
///
/// Returns the reordered `(doc_id, score)` pairs and the reranker explanation
/// per kept document. The order is deterministic: reranker score descending,
/// then document id ascending.
fn rerank_candidates(
    state: &AppState,
    candidates: &[(u32, f32)],
    explanations: &HashMap<u32, Vec<TermExplanation>>,
    query_terms: &[String],
    model: &rerank::Model,
    k: usize,
) -> Result<RerankedPool, SearchError> {
    let lengths: Vec<u32> = candidates
        .iter()
        .map(|&(doc_id, _)| document_length(state, doc_id))
        .collect();
    let length_ranks = rerank::doc_length_ranks(&lengths);
    let mut rescored: Vec<(u32, f32, RerankerExplanation)> = Vec::with_capacity(candidates.len());
    for (position, &(doc_id, bm25_score)) in candidates.iter().enumerate() {
        let term_contributions =
            term_contributions(explanations.get(&doc_id).map_or(&[][..], Vec::as_slice));
        let features = rerank::feature_vector(&rerank::FeatureInput {
            bm25_score,
            term_contributions: &term_contributions,
            query_terms,
            doc_length: lengths[position],
            doc_length_rank: length_ranks[position],
        });
        let score = model.score(&features)?;
        let contributions = model.contributions(&features)?;
        rescored.push((
            doc_id,
            score,
            reranker_explanation(&features, &contributions, score),
        ));
    }
    rescored.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    rescored.truncate(k);
    let mut reranked = HashMap::with_capacity(rescored.len());
    let mut ordered = Vec::with_capacity(rescored.len());
    for (doc_id, score, explanation) in rescored {
        ordered.push((doc_id, score));
        let _ = reranked.insert(doc_id, explanation);
    }
    Ok((ordered, reranked))
}

/// Sums the explanation's per-field contributions per distinct query term.
///
/// Concept expansions (weight below `1.0`) are left out: the feature contract
/// ranks query terms only, matching `python/ranker/features.py`, whose term
/// list comes from the raw query.
fn term_contributions(entries: &[TermExplanation]) -> Vec<(String, f32)> {
    let mut contributions: BTreeMap<String, f32> = BTreeMap::new();
    for entry in entries {
        if entry.weight < 1.0 {
            continue;
        }
        *contributions.entry(entry.term.clone()).or_insert(0.0) += entry.contribution;
    }
    contributions.into_iter().collect()
}

/// The analyzed query tokens, in order and with repeats.
///
/// This mirrors the `analyze(query)` term list of
/// `python/ranker/features.py` on the serving analyzer: the raw query string
/// is split verbatim (field filters and quotes included) with
/// [`for_each_token`].
fn query_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for_each_token(query, |token| terms.push(token.to_owned()));
    terms
}

/// Document length in analyzed tokens: the sum of its per-field lengths.
fn document_length(state: &AppState, doc_id: u32) -> u32 {
    state
        .field_lengths
        .get(doc_index(doc_id))
        .map_or(0, |lengths| {
            lengths
                .iter()
                .fold(0_u32, |total, &value| total.saturating_add(value))
        })
}

/// Builds the reranker explanation from the feature vector and contributions.
fn reranker_explanation(
    features: &[f32; rerank::FEATURES.len()],
    contributions: &[f32],
    score: f32,
) -> RerankerExplanation {
    let mut ranked: Vec<(usize, f32)> = contributions
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, contribution)| contribution != 0.0)
        .collect();
    ranked.sort_by(|left, right| {
        right
            .1
            .abs()
            .total_cmp(&left.1.abs())
            .then_with(|| rerank::FEATURES[left.0].cmp(rerank::FEATURES[right.0]))
    });
    RerankerExplanation {
        score,
        top_features: ranked
            .iter()
            .take(TOP_FEATURES)
            .map(|&(slot, contribution)| RerankerFeature {
                name: rerank::FEATURES[slot].to_owned(),
                value: features[slot],
                contribution,
            })
            .collect(),
    }
}

/// Reorders a returned result pool by a document attribute.
///
/// `results` is the top-k pool already selected by relevance, so this sorts
/// that pool, not the whole corpus (see [`SortOrder`]). The sort is stable:
/// documents with equal or missing keys keep their relevance order.
#[must_use]
pub fn sort_results(
    state: &AppState,
    mut results: Vec<SearchResult>,
    order: SortOrder,
) -> Vec<SearchResult> {
    match order {
        SortOrder::Relevance => {}
        SortOrder::StartDate => results.sort_by_key(|result| {
            std::cmp::Reverse(
                attribute_row(state, &result.nct_id).and_then(|row| row.start_date_days),
            )
        }),
        SortOrder::Enrollment => results.sort_by_key(|result| {
            std::cmp::Reverse(attribute_row(state, &result.nct_id).and_then(|row| row.enrollment))
        }),
        SortOrder::Distance => results.sort_by(|left, right| {
            let by_distance = match (left.distance_km, right.distance_km) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            by_distance
                .then_with(|| right.score.total_cmp(&left.score))
                .then_with(|| left.nct_id.cmp(&right.nct_id))
        }),
    }
    results
}

/// Attribute row of one result, when the document is in the index.
fn attribute_row(
    state: &AppState,
    nct_id: &str,
) -> Option<browspriv_indexer::attributes::AttributeRow> {
    let doc_id = *state.doc_ids.get(nct_id)?;
    state.attributes.row(doc_id)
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
    rank_with_ranking(state, query, k, attribute_filter, post_pool, &state.ranking)
}

/// Like [`rank_with_pool`], scoring with explicit field weights instead of the
/// ones resolved at startup.
///
/// # Errors
///
/// Returns [`SearchError`] when a segment posting list is malformed.
pub fn rank_with_ranking(
    state: &AppState,
    query: &str,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
    post_pool: usize,
    ranking: &RankingConfig,
) -> Result<Vec<(u32, f32)>, SearchError> {
    let parsed = browspriv_engine::parse_query(query);
    Ok(rank_candidates(
        state,
        &parsed,
        k,
        attribute_filter,
        post_pool,
        ranking,
        None,
        None,
    )?
    .candidates)
}

/// Expands `parsed` and ranks its clauses, optionally filtering attributes.
///
/// `expansion` adds the concept-expanded terms of the query at their lower
/// weight; they are optional (never required) so they only widen recall.
///
/// The retrieval runs in the engine ([`retrieve_parallel`]; the plain `retrieve`
/// when there is one segment or one worker) over a [`SegmentIndex`] built from
/// this request's `Arc<AppState>` snapshot: the snapshot owns the segment
/// readers and the document-frequency cache, so a concurrent swap cannot
/// change what this request reads.
#[allow(clippy::too_many_arguments)] // retrieval context is flat by design.
fn rank_candidates(
    state: &AppState,
    parsed: &browspriv_engine::Query,
    k: usize,
    attribute_filter: Option<(AttributeFilter, FilterMode)>,
    post_pool: usize,
    ranking: &RankingConfig,
    expansion: Option<&ConceptDictionary>,
    geo: Option<GeoFilter>,
) -> Result<Ranked, SearchError> {
    if !has_positive_text(parsed) {
        return Err(SearchError::InvalidQuery(MISSING_TEXT_MESSAGE.to_owned()));
    }
    if k == 0 {
        return Ok(Ranked {
            candidates: Vec::new(),
            explanations: HashMap::new(),
            matched_fields: HashMap::new(),
            timings: StageTimings::new(),
        });
    }
    let mut timings = StageTimings::new();
    let plan_start = Instant::now();
    let term_plan = plan_query_terms(state, parsed, &mut timings);
    timings.plan_ns = elapsed_ns(plan_start);

    let mut specs: Vec<TermSpec> = Vec::new();
    let mut phrase_specs: Vec<PhraseSpec> = Vec::new();
    let mut filters: Vec<MetaFilter> = Vec::new();

    let expand_start = Instant::now();
    expand_clauses(
        parsed,
        &term_plan,
        expansion,
        &mut specs,
        &mut phrase_specs,
        &mut filters,
    );
    let plan = build_plan(&specs, &phrase_specs);
    timings.expand_ns = elapsed_ns(expand_start);

    let pre_filter = match attribute_filter {
        Some((filter, FilterMode::Pre)) => Some(filter),
        _ => None,
    };
    // The post-filter mode ranks the best `post_pool` documents before
    // filtering, so its bounded set is that much larger.
    let capacity = match attribute_filter {
        Some((_, FilterMode::Post)) => post_pool.max(k),
        _ => k,
    };

    let weights: Vec<f32> = Field::ALL
        .iter()
        .map(|field| ranking.weight(*field))
        .collect();
    let field_priority: Vec<u8> = SNIPPET_ORDER.iter().map(|field| field.id()).collect();
    let source = SegmentIndex::new(
        &state.segments,
        &state.field_lengths,
        &state.field_avgdl,
        &state.df_cache,
    )
    .map_err(|error| SearchError::Source(error.to_string()))?;
    // Radius in `accept`: candidates are geo-filtered before the top-k cut.
    let accept = |doc_id: u32| {
        filters.iter().all(|f| filter_matches(state, doc_id, f))
            && pre_filter.is_none_or(|f| f.matches(&state.attributes, doc_id))
            && geo.is_none_or(|g| {
                g.radius_km()
                    .is_none_or(|r| geo_radius_matches(state, doc_id, g, r))
            })
    };
    let config = RetrieverConfig {
        k: capacity,
        params: Bm25Params { k1: K1, b: B },
        weights: &weights,
        field_priority: &field_priority,
        accept: Some(&accept),
        block_max: block_max_enabled(),
        threshold: f32::NEG_INFINITY,
    };

    let retrieval_start = Instant::now();
    let (mut documents, retrieval_stats) = retrieve_parallel(
        &source,
        &plan,
        &config,
        segment_workers(),
        segment_seed_enabled(),
    )?;
    timings.score_ns = elapsed_ns(retrieval_start);
    record_retrieval(&mut timings, &retrieval_stats);

    let post_filter_start = Instant::now();
    if let Some((filter, FilterMode::Post)) = attribute_filter {
        documents.retain(|hit| filter.matches(&state.attributes, hit.doc_id));
    }
    timings.post_filter_ns = elapsed_ns(post_filter_start);
    documents.truncate(k);

    let labels = plan_labels(&plan);
    let mut candidates = Vec::with_capacity(documents.len());
    let mut explanations = HashMap::new();
    let mut matched_fields = HashMap::new();
    for hit in documents {
        candidates.push((hit.doc_id, hit.score));
        let _ = explanations.insert(hit.doc_id, explain_entries(&labels, &hit.contributions));
        if let Some(field) = hit.matched_field.and_then(Field::from_id) {
            let _ = matched_fields.insert(hit.doc_id, field);
        }
    }

    Ok(Ranked {
        candidates,
        explanations,
        matched_fields,
        timings,
    })
}

/// Converts the expanded server clauses into the engine's query plan.
fn build_plan(specs: &[TermSpec], phrases: &[PhraseSpec]) -> QueryPlan {
    QueryPlan {
        terms: specs
            .iter()
            .map(|spec| TermQuery {
                term: spec.term.clone(),
                fields: spec.fields.iter().map(|field| field.id()).collect(),
                weight: spec.weight,
                required: spec.required,
                negated: spec.negated,
            })
            .collect(),
        phrases: phrases
            .iter()
            .map(|phrase| PhraseQuery {
                terms: phrase.terms.clone(),
                // Only fields that store positions can prove adjacency, and
                // the first matching field is the reported one, so pass them in
                // snippet-priority order (the ordering the old matcher applied
                // after the fact).
                fields: SNIPPET_ORDER
                    .iter()
                    .filter(|field| field.stores_positions())
                    .map(|field| field.id())
                    .collect(),
                negated: phrase.negated,
            })
            .collect(),
    }
}

/// Explanation labels per plan position: terms first, phrases after, matching
/// the order [`retrieve`] numbers its cursors in.
fn plan_labels(plan: &QueryPlan) -> Vec<String> {
    plan.terms
        .iter()
        .map(|term| term.term.clone())
        .chain(plan.phrases.iter().map(|phrase| phrase.terms.join(" ")))
        .collect()
}

/// Maps engine contributions to the served explanation entries.
fn explain_entries(labels: &[String], contributions: &[TermContribution]) -> Vec<TermExplanation> {
    contributions
        .iter()
        .map(|entry| TermExplanation {
            term: labels.get(entry.term_index).cloned().unwrap_or_default(),
            field: Field::from_id(entry.field)
                .map_or_else(|| entry.field.to_string(), |field| field.name().to_owned()),
            idf: entry.idf,
            tf: entry.tf,
            contribution: entry.contribution,
            weight: entry.weight,
        })
        .collect()
}

/// Copies the engine's counters and phase timings into the stage record.
fn record_retrieval(timings: &mut StageTimings, stats: &RetrievalStats) {
    timings.decode_ns = stats.decode_ns;
    // The block-at-a-time cursor has no merge phase: a term's field lists are
    // read in place, never merged into vectors.
    timings.merge_ns = 0;
    timings.df_ns = stats.prepare_ns.saturating_sub(stats.decode_ns);
    timings.explain_ns = stats.explain_ns;
    timings.postings = stats.postings;
    timings.blocks = stats.blocks;
    timings.docs_scored = stats.docs_scored;
    timings.df_scans = stats.df_scans;
    timings.df_hits = stats.df_hits;
    timings.terms = stats.terms;
    timings.phrases = stats.phrases;
}

/// Whether block-level bounds are enabled (`BROWS_PRIV_BLOCK_MAX=off` turns
/// them off for an A/B measurement; the default is on).
fn block_max_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        !std::env::var("BROWS_PRIV_BLOCK_MAX").is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
    })
}

/// Number of segment-parallel retrieval workers.
///
/// Defaults to the machine's available parallelism (`available_parallelism`,
/// which honours CPU affinity). `BROWS_PRIV_SEGMENT_WORKERS=off` (or `0`/`1`)
/// forces the single-threaded retrieval path for an A/B measurement; an
/// explicit count is clamped to `1..=64`. The value is read once per process.
fn segment_workers() -> usize {
    static WORKERS: OnceLock<usize> = OnceLock::new();
    *WORKERS.get_or_init(|| match std::env::var("BROWS_PRIV_SEGMENT_WORKERS") {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "1" | "off" | "false" | "no" => 1,
            text => text
                .parse::<usize>()
                .map_or_else(|_| default_segment_workers(), |count| count.clamp(1, 64)),
        },
        Err(_) => default_segment_workers(),
    })
}

/// The machine's available parallelism, at least one.
fn default_segment_workers() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

/// Whether segment workers share their k-th score as a pruning seed.
///
/// On by default. `BROWS_PRIV_SEGMENT_SEED=off` disables it for an A/B
/// measurement of the shared-threshold path.
fn segment_seed_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        !std::env::var("BROWS_PRIV_SEGMENT_SEED").is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
    })
}

/// Whether `parsed` has at least one clause that retrieves on its own.
///
/// A positive term, a positive phrase, or a positive text-field filter
/// (`condition:`, `intervention:`, `title:`) produces candidates. `status:`,
/// `phase:`, `country:`, `city:` and `state:` filters only narrow retrieved
/// candidates and negated clauses only exclude documents, so a query built
/// solely from those has an empty retrieval plan and would otherwise return
/// an empty result set that reads as "no matching trials".
fn has_positive_text(parsed: &browspriv_engine::Query) -> bool {
    parsed.clauses.iter().any(|clause| match clause {
        Clause::Term { negated, .. } => !negated,
        Clause::Phrase { terms, negated, .. } => !negated && !normalize_phrase(terms).is_empty(),
        Clause::Filter { field, negated, .. } => {
            !negated
                && matches!(
                    field,
                    QueryField::Condition | QueryField::Intervention | QueryField::Title
                )
        }
    })
}

/// Expands the parsed query into term specs, phrases and metadata filters.
///
/// Plain terms are filtered through `plan`; a single-word phrase is treated as
/// a required term and is never planned, so an exact phrase keeps its meaning.
fn expand_clauses(
    parsed: &browspriv_engine::Query,
    plan: &TermPlan,
    expansion: Option<&ConceptDictionary>,
    specs: &mut Vec<TermSpec>,
    phrases: &mut Vec<PhraseSpec>,
    filters: &mut Vec<MetaFilter>,
) {
    for clause in &parsed.clauses {
        match clause {
            Clause::Term { term, negated } => {
                expand_term_planned(term, &ALL_FIELDS, false, *negated, plan, specs);
            }
            Clause::Phrase { terms, negated, .. } => {
                let terms = normalize_phrase(terms);
                if terms.len() == 1 {
                    expand_term(&terms[0], &ALL_FIELDS, true, *negated, specs);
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
                    expand_term(value, &CONDITION_FIELDS, true, *negated, specs);
                }
                QueryField::Intervention => {
                    expand_term(value, &INTERVENTION_FIELDS, true, *negated, specs);
                }
                QueryField::Title => {
                    expand_term(value, &TITLE_FIELDS, true, *negated, specs);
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
                QueryField::City => {
                    if !value.trim().is_empty() {
                        filters.push(MetaFilter::City {
                            wanted: value.clone(),
                            negated: *negated,
                        });
                    }
                }
                QueryField::State => {
                    if !value.trim().is_empty() {
                        filters.push(MetaFilter::State {
                            wanted: value.clone(),
                            negated: *negated,
                        });
                    }
                }
            },
        }
    }
    if let Some(dictionary) = expansion {
        add_expansion_specs(dictionary, parsed, specs);
    }
}

/// Plans the plain free-text terms of `parsed`.
///
/// Only [`Clause::Term`] contributes candidates: negated terms must keep
/// excluding documents, field filters and phrases are already selective, and
/// concept expansions are weighted alternatives rather than query terms.
/// Candidates are the exact tokens [`expand_term`] would score, so the
/// planner's stopword rule sees the same strings as retrieval.
fn plan_query_terms(
    state: &AppState,
    parsed: &browspriv_engine::Query,
    timings: &mut StageTimings,
) -> TermPlan {
    let mut candidates: Vec<String> = Vec::new();
    for clause in &parsed.clauses {
        if let Clause::Term {
            term,
            negated: false,
        } = clause
        {
            for_each_token(term, |token| candidates.push(token.to_owned()));
        }
    }
    let document_count = u32::try_from(state.document_count()).unwrap_or(u32::MAX);
    let plan = planning::plan_terms(
        &candidates,
        document_count,
        FIELD_COUNT,
        planner_policy(),
        |term| term_posting_volume(state, term),
    );
    timings.dropped_stopwords =
        u64::try_from(plan.dropped_count(DropReason::Stopword)).unwrap_or(u64::MAX);
    timings.dropped_high_df =
        u64::try_from(plan.dropped_count(DropReason::HighDocumentFrequency)).unwrap_or(u64::MAX);
    timings.planner_fallback = plan.fallback;
    plan
}

/// Total postings of `term` over every field and segment, read from the
/// dictionaries without decoding a posting list.
fn term_posting_volume(state: &AppState, term: &str) -> u64 {
    let mut volume = 0_u64;
    for field in ALL_FIELDS {
        let key = field.term_key(term);
        for segment in &state.segments {
            volume += u64::from(segment.doc_freq(&key));
        }
    }
    volume
}

/// Expands `text` with the index analyzer into term specs, skipping terms the
/// query plan dropped.
fn expand_term_planned(
    text: &str,
    fields: &'static [Field],
    required: bool,
    negated: bool,
    plan: &TermPlan,
    specs: &mut Vec<TermSpec>,
) {
    for_each_token(text, |term| {
        if !negated && plan.skips(term) {
            return;
        }
        specs.push(TermSpec {
            term: term.to_owned(),
            fields,
            required,
            negated,
            weight: 1.0,
        });
    });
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
            weight: 1.0,
        });
    });
}

/// Sets the process-wide expansion switch.
///
/// The binary calls this once after parsing `--expand on|off`; tests and
/// library users can call it too. It overrides `BROWS_PRIV_EXPAND`.
pub fn set_expand(enabled: bool) {
    EXPAND.store(
        if enabled { EXPAND_ON } else { EXPAND_OFF },
        Ordering::Relaxed,
    );
}

/// Whether concept expansion is enabled.
///
/// An explicit [`set_expand`] wins; otherwise `BROWS_PRIV_EXPAND`
/// (`1`/`on`/`true`, case-insensitive) decides, and the default is off.
#[must_use]
pub fn expand_enabled() -> bool {
    match EXPAND.load(Ordering::Relaxed) {
        EXPAND_ON => true,
        EXPAND_OFF => false,
        _ => {
            let enabled = std::env::var("BROWS_PRIV_EXPAND").is_ok_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "on" | "true" | "yes"
                )
            });
            EXPAND.store(
                if enabled { EXPAND_ON } else { EXPAND_OFF },
                Ordering::Relaxed,
            );
            enabled
        }
    }
}

/// Whether concept expansion is enabled, honouring a per-request override.
#[must_use]
pub fn expand_enabled_with(expand: Option<bool>) -> bool {
    expand.unwrap_or_else(expand_enabled)
}

/// The expansion dictionary, when expansion is enabled.
///
/// Loaded once per process; a missing or unreadable artifact disables
/// expansion instead of failing the request.
fn expand_dictionary() -> Option<&'static ConceptDictionary> {
    if !expand_enabled() {
        return None;
    }
    DICTIONARY.get_or_init(load_concept_dictionary).as_ref()
}

/// The expansion dictionary under a per-request override.
///
/// `Some(true)` loads the dictionary even when the process default is off,
/// `Some(false)` disables expansion for this request, and `None` keeps the
/// process-wide behaviour of [`expand_dictionary`].
fn expand_dictionary_with(expand: Option<bool>) -> Option<&'static ConceptDictionary> {
    match expand {
        Some(false) => None,
        Some(true) => DICTIONARY.get_or_init(load_concept_dictionary).as_ref(),
        None => expand_dictionary(),
    }
}

/// The concept dictionary for profile extraction.
///
/// Extraction is a separate consumer of the same MeSH/RxNorm dictionaries as
/// query expansion, so the dictionary is loaded on first use even when
/// expansion is switched off. A missing or unreadable artifact yields `None`
/// and the extractor falls back to its lexicon.
pub fn extraction_dictionary() -> Option<&'static ConceptDictionary> {
    DICTIONARY.get_or_init(load_concept_dictionary).as_ref()
}

/// Decompressed ontology dictionary texts, in [`ONTOLOGY_FILES`] order.
///
/// The files are read from `BROWS_PRIV_ONTOLOGY_DIR` (default
/// [`DEFAULT_ONTOLOGY_DIR`]); unreadable or undecodable files are skipped with
/// a message, and an empty vector means no dictionary is available.
pub(crate) fn ontology_texts() -> Vec<String> {
    let directory = std::env::var_os("BROWS_PRIV_ONTOLOGY_DIR")
        .map_or_else(|| PathBuf::from(DEFAULT_ONTOLOGY_DIR), PathBuf::from);
    let mut texts: Vec<String> = Vec::new();
    for name in ONTOLOGY_FILES {
        let path = directory.join(name);
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(decoded) = zstd::decode_all(bytes.as_slice()) else {
            eprintln!("concept dictionary: cannot decompress {}", path.display());
            continue;
        };
        match String::from_utf8(decoded) {
            Ok(text) => texts.push(text),
            Err(_) => eprintln!("concept dictionary: {} is not UTF-8", path.display()),
        }
    }
    texts
}

/// Loads the zstd-compressed dictionaries from `BROWS_PRIV_ONTOLOGY_DIR`
/// (default [`DEFAULT_ONTOLOGY_DIR`]).
fn load_concept_dictionary() -> Option<ConceptDictionary> {
    let texts = ontology_texts();
    if texts.is_empty() {
        return None;
    }
    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    match ConceptDictionary::from_tsv(&borrowed) {
        Ok(dictionary) => Some(dictionary),
        Err(error) => {
            eprintln!("concept expansion: {error}");
            None
        }
    }
}

/// Appends `0.5`-weighted optional specs for the concepts matched in the
/// query's positive free-text terms.
///
/// Terms already present in the query are skipped: the exact query term keeps
/// its `1.0` weight.
fn add_expansion_specs(
    dictionary: &ConceptDictionary,
    parsed: &browspriv_engine::Query,
    specs: &mut Vec<TermSpec>,
) {
    let mut text = String::new();
    for clause in &parsed.clauses {
        if let Clause::Term {
            term,
            negated: false,
        } = clause
        {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(term);
        }
    }
    if text.is_empty() {
        return;
    }
    let tokens = browspriv_engine::tokenize(&text);
    let mut present: BTreeSet<String> = specs.iter().map(|spec| spec.term.clone()).collect();
    for expanded in dictionary.expand(&tokens) {
        if expanded.weight >= EXACT_WEIGHT {
            continue;
        }
        for_each_token(expanded.term, |term| {
            if present.insert(term.to_owned()) {
                specs.push(TermSpec {
                    term: term.to_owned(),
                    fields: &ALL_FIELDS,
                    required: false,
                    negated: false,
                    weight: expanded.weight,
                });
            }
        });
    }
}

/// Converts a document id to an index into the in-memory vectors.
///
/// Document ids are validated against the document count by the segment
/// reader, so the conversion is lossless on every 32- or 64-bit target.
#[allow(clippy::cast_possible_truncation)] // u32 -> usize is lossless on 32/64-bit targets.
fn doc_index(doc_id: u32) -> usize {
    doc_id as usize
}

/// Builds the snippet of one parsed record, preferring the snippet order
/// among the fields that matched.
///
/// The record is decoded on demand for the top results only, so snippets do
/// not require every record to stay resident.
fn build_snippet_from_value(value: &Value, field: Field, terms: &[String]) -> String {
    let text = field
        .extract(value)
        .or_else(|| Field::Summary.extract(value))
        .or_else(|| Field::BriefTitle.extract(value))
        .unwrap_or_default();
    make_snippet(&text, terms, SNIPPET_MAX_CHARS)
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
        MetaFilter::City { wanted, negated } => (
            location_field_matches(state, doc_id, "city", wanted),
            *negated,
        ),
        MetaFilter::State { wanted, negated } => (
            location_field_matches(state, doc_id, "state", wanted),
            *negated,
        ),
    };
    matched != negated
}

/// Whether the record of `doc_id` lists `wanted` among its countries.
fn country_matches(state: &AppState, doc_id: u32, wanted: &str) -> bool {
    let Some(raw) = state.record_by_id(doc_id).ok().flatten() else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    value
        .get("countries")
        .and_then(Value::as_array)
        .is_some_and(|countries| {
            countries
                .iter()
                .filter_map(Value::as_str)
                .any(|country| country.eq_ignore_ascii_case(wanted))
        })
}

/// Whether any location of `doc_id`'s record has `field` equal to `wanted`
/// (case-insensitive, trimmed). Records without `locations`, blank wanted
/// values and blank location values never match.
fn location_field_matches(state: &AppState, doc_id: u32, field: &str, wanted: &str) -> bool {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return false;
    }
    let Some(raw) = state.record_by_id(doc_id).ok().flatten() else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    locations_of(&value).is_some_and(|locations| {
        locations.iter().any(|location| {
            location
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|text| {
                    let text = text.trim();
                    !text.is_empty() && text.eq_ignore_ascii_case(wanted)
                })
        })
    })
}

/// The `locations` array of a record, when present and an array. Older
/// records may lack the field entirely; those read as no locations.
fn locations_of(value: &Value) -> Option<&Vec<Value>> {
    value.get("locations").and_then(Value::as_array)
}

/// Nearest distance in kilometres from (`lat`, `lon`) to a geo-complete
/// location of `value` (both coordinates present), or `None` when the
/// record has no such location.
fn nearest_distance_km(value: &Value, lat: f64, lon: f64) -> Option<f64> {
    locations_of(value)?
        .iter()
        .filter_map(|location| {
            let site_lat = location.get("lat").and_then(Value::as_f64)?;
            let site_lon = location.get("lon").and_then(Value::as_f64)?;
            Some(haversine_km(lat, lon, site_lat, site_lon))
        })
        .min_by(f64::total_cmp)
}

/// Whether `doc_id` has a geo-complete location within `radius_km` of the
/// reference point (unrounded haversine distance).
fn geo_radius_matches(state: &AppState, doc_id: u32, geo: GeoFilter, radius_km: f64) -> bool {
    let Some(raw) = state.record_by_id(doc_id).ok().flatten() else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    nearest_distance_km(&value, geo.lat(), geo.lon()).is_some_and(|d| d <= radius_km)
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

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty` reads better than comparing lengths in tests.
mod tests {
    use browspriv_engine::{Bm25Params, Bm25f, InMemoryIndex};
    use browspriv_indexer::fields::Field;
    use serde_json::{Value, json};

    use super::{
        AttributeFilter, FilterMode, GeoFilter, MISSING_TEXT_MESSAGE, POST_FILTER_POOL,
        SearchError, SearchOptions, SexFilter, SortOrder, TOP_FEATURES, document_length,
        expand_dictionary_with, expand_enabled_with, haversine_km, query_terms, rank,
        rank_with_ranking, search, search_with_filter, search_with_options, sort_results,
        term_contributions,
    };
    use crate::fixtures::{TEST_MODEL, state_from_docs, state_from_docs_reranked, test_state};
    use crate::ranking::RankingConfig;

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
    fn stopwords_do_not_change_the_ranking() {
        let (_dir, state) = test_state();
        let plain = rank(&state, "breast cancer", 10, None).expect("rank");
        let planned = rank(&state, "the breast cancer of", 10, None).expect("rank");
        assert_eq!(plain, planned);
    }

    #[test]
    fn a_stopword_only_query_still_retrieves() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "the effect of care"}),
            json!({"nct_id": "NCT00000002", "brief_title": "and control"}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        // Every term is a stopword: the never-empty rule keeps the query and
        // the documents that contain those words are still reachable.
        let results = search(&state, "the of", 10).expect("search");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].nct_id, "NCT00000001");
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

    /// Docs at known places around Ghent, all with identical searchable text
    /// so scores tie: Ghent, Brussels, Berlin, no locations, Ghent without
    /// a latitude.
    fn geo_docs() -> Vec<Value> {
        vec![
            json!({"nct_id": "NCT00000001", "brief_title": "Breast cancer trial",
                "locations": [{"facility": "AZ Maria Middelares", "city": "Ghent",
                    "state": "Oost-Vlaanderen", "zip": "9000", "country": "Belgium",
                    "lat": 51.05, "lon": 3.71667}]}),
            json!({"nct_id": "NCT00000002", "brief_title": "Breast cancer trial",
                "locations": [{"facility": "", "city": "Brussels",
                    "state": "Brussels-Capital", "zip": "1000", "country": "Belgium",
                    "lat": 50.85, "lon": 4.35}]}),
            json!({"nct_id": "NCT00000003", "brief_title": "Breast cancer trial",
                "locations": [{"facility": "", "city": "Berlin", "state": "",
                    "zip": "10115", "country": "Germany", "lat": 52.52, "lon": 13.405}]}),
            json!({"nct_id": "NCT00000004", "brief_title": "Breast cancer trial"}),
            json!({"nct_id": "NCT00000005", "brief_title": "Breast cancer trial",
                "locations": [{"facility": "", "city": "Ghent",
                    "state": "Oost-Vlaanderen", "zip": "", "country": "",
                    "lat": null, "lon": 3.71667}]}),
        ]
    }

    fn geo_options(geo: Option<GeoFilter>) -> SearchOptions {
        SearchOptions {
            rerank: false,
            expand: Some(false),
            geo,
        }
    }

    #[test]
    fn haversine_matches_known_distances() {
        assert_eq!(haversine_km(51.05, 3.71667, 51.05, 3.71667), 0.0);
        let ghent_brussels = haversine_km(51.05, 3.71667, 50.85, 4.35);
        assert!(
            (46.0..=52.0).contains(&ghent_brussels),
            "Ghent-Brussels {ghent_brussels} km"
        );
        // Symmetric.
        let back = haversine_km(50.85, 4.35, 51.05, 3.71667);
        assert!((ghent_brussels - back).abs() < 1e-9);
        // Antimeridian: 179.9 to -179.9 at the equator is 0.2 degrees.
        let across = haversine_km(0.0, 179.9, 0.0, -179.9);
        assert!((10.0..=35.0).contains(&across), "antimeridian {across} km");
    }

    #[test]
    fn city_and_state_filters_match_any_location() {
        let (_dir, state) = state_from_docs(&geo_docs());
        let ids = |query: &str| {
            search(&state, query, 10)
                .expect("search")
                .iter()
                .map(|r| r.nct_id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids("cancer city:ghent"),
            ["NCT00000001", "NCT00000005"],
            "case-insensitive city, incl. the geo-incomplete Ghent doc"
        );
        assert_eq!(ids("cancer CITY:Brussels"), ["NCT00000002"]);
        assert_eq!(
            ids("cancer state:oost-vlaanderen"),
            ["NCT00000001", "NCT00000005"]
        );
        assert_eq!(ids("cancer state:Brussels-Capital"), ["NCT00000002"]);
        assert_eq!(ids("cancer city:Berlin"), ["NCT00000003"]);
        assert!(ids("cancer city:Paris").is_empty(), "no matching city");
        assert!(
            ids("cancer state:Berlin").is_empty(),
            "blank state matches nothing"
        );
        // Negated city keeps the non-Ghent docs (incl. the location-less one).
        assert_eq!(
            ids("cancer -city:Ghent"),
            ["NCT00000002", "NCT00000003", "NCT00000004"]
        );
    }

    #[test]
    fn radius_filter_keeps_only_geo_complete_sites_inside() {
        let (_dir, state) = state_from_docs(&geo_docs());
        let ghent = GeoFilter::new(51.05, 3.71667, Some(25.0));
        let near = search_with_options(&state, "cancer", 10, None, geo_options(Some(ghent)))
            .expect("search");
        assert_eq!(
            near.iter().map(|r| r.nct_id.as_str()).collect::<Vec<_>>(),
            ["NCT00000001"],
            "radius 25 km: Ghent only; geo-incomplete and far docs excluded"
        );
        assert_eq!(near[0].distance_km, Some(0.0));

        let wide = GeoFilter::new(51.05, 3.71667, Some(100.0));
        let both = search_with_options(&state, "cancer", 10, None, geo_options(Some(wide)))
            .expect("search");
        assert_eq!(both.len(), 2);
        let brussels = both
            .iter()
            .find(|r| r.nct_id == "NCT00000002")
            .expect("brussels doc");
        let distance = brussels.distance_km.expect("distance");
        assert!((40.0..=55.0).contains(&distance), "{distance}");
        assert_eq!(
            (distance * 10.0).round(),
            distance * 10.0,
            "distance rounded to one decimal"
        );
    }

    #[test]
    fn distance_present_only_with_reference_point_and_complete_site() {
        let (_dir, state) = state_from_docs(&geo_docs());
        let point = GeoFilter::new(51.05, 3.71667, None);
        let results = search_with_options(&state, "cancer", 10, None, geo_options(Some(point)))
            .expect("search");
        assert_eq!(results.len(), 5);
        let by_id = |id: &str| {
            results
                .iter()
                .find(|r| r.nct_id == id)
                .expect("result")
                .distance_km
        };
        assert_eq!(by_id("NCT00000001"), Some(0.0));
        assert!(by_id("NCT00000003").is_some_and(|d| d > 300.0));
        assert_eq!(by_id("NCT00000004"), None, "no locations: no distance");
        assert_eq!(by_id("NCT00000005"), None, "lat null: no distance");

        let plain = search(&state, "cancer", 10).expect("search");
        assert!(
            plain.iter().all(|r| r.distance_km.is_none()),
            "no reference point: distance omitted everywhere"
        );
    }

    #[test]
    fn sort_by_distance_orders_pool_with_missing_last() {
        let (_dir, state) = state_from_docs(&geo_docs());
        let point = GeoFilter::new(51.05, 3.71667, None);
        let pool = search_with_options(&state, "cancer", 10, None, geo_options(Some(point)))
            .expect("search");
        let sorted = sort_results(&state, pool, SortOrder::Distance);
        assert_eq!(
            sorted.iter().map(|r| r.nct_id.as_str()).collect::<Vec<_>>(),
            [
                "NCT00000001",
                "NCT00000002",
                "NCT00000003",
                "NCT00000004",
                "NCT00000005"
            ],
            "ascending distance, distance-less last (score tie: NCT id)"
        );
    }

    #[test]
    fn filter_only_and_negation_only_queries_are_rejected() {
        let (_dir, state) = test_state();
        for query in [
            "status:RECRUITING",
            "country:India",
            "city:Ghent",
            "state:Oost-Vlaanderen",
            "phase:PHASE3",
            "-placebo",
            "-status:recruiting",
            "-\"breast cancer\"",
            "",
        ] {
            let error = search(&state, query, 10).expect_err(query);
            assert!(
                matches!(&error, SearchError::InvalidQuery(message) if message == MISSING_TEXT_MESSAGE),
                "{query:?}: {error:?}"
            );
            assert_eq!(error.to_string(), MISSING_TEXT_MESSAGE, "{query:?}");
            // The measurement entry point shares the validation.
            assert!(matches!(
                rank(&state, query, 10, None),
                Err(SearchError::InvalidQuery(_))
            ));
        }
        // A filter-only query is rejected even when k is 0.
        assert!(matches!(
            search(&state, "status:RECRUITING", 0),
            Err(SearchError::InvalidQuery(_))
        ));
    }

    #[test]
    fn positive_text_phrases_and_text_fields_are_not_rejected() {
        let (_dir, state) = test_state();
        // Text, phrase, text+filter and the text-field filters still retrieve.
        assert_eq!(search(&state, "breast", 10).expect("text").len(), 2);
        assert_eq!(
            search(&state, "\"breast cancer\"", 10)
                .expect("phrase")
                .len(),
            2
        );
        assert_eq!(
            search(&state, "breast status:recruiting", 10)
                .expect("text+filter")
                .len(),
            2
        );
        assert_eq!(
            search(&state, "condition:breast", 10)
                .expect("condition")
                .len(),
            2
        );
        assert_eq!(
            search(&state, "intervention:metformin", 10)
                .expect("intervention")
                .len(),
            1
        );
        assert!(search(&state, "breast", 0).expect("zero k").is_empty());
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
            ..AttributeFilter::default()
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

    #[test]
    fn attribute_filter_checks_sex() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "female only", "sex": "FEMALE"}),
            json!({"nct_id": "NCT00000002", "brief_title": "male only", "sex": "MALE"}),
            json!({"nct_id": "NCT00000003", "brief_title": "both sexes", "sex": "ALL"}),
            json!({"nct_id": "NCT00000004", "brief_title": "sex not recorded"}),
        ];
        let (_dir, state) = state_from_docs(&docs);

        let female = AttributeFilter {
            sex: Some(SexFilter::Female),
            ..AttributeFilter::default()
        };
        assert!(female.matches(&state.attributes, 0));
        assert!(!female.matches(&state.attributes, 1));
        assert!(female.matches(&state.attributes, 2));
        assert!(female.matches(&state.attributes, 3), "absent is open");

        let male = AttributeFilter {
            sex: Some(SexFilter::Male),
            ..AttributeFilter::default()
        };
        assert!(!male.matches(&state.attributes, 0));
        assert!(male.matches(&state.attributes, 1));
        assert!(male.matches(&state.attributes, 2));
        assert!(male.matches(&state.attributes, 3));

        // No registry code represents a non-binary restriction, so `Other`
        // matches only open trials.
        let other = AttributeFilter {
            sex: Some(SexFilter::Other),
            ..AttributeFilter::default()
        };
        assert!(!other.matches(&state.attributes, 0));
        assert!(!other.matches(&state.attributes, 1));
        assert!(other.matches(&state.attributes, 2));
        assert!(other.matches(&state.attributes, 3));

        let all = AttributeFilter {
            sex: Some(SexFilter::All),
            ..AttributeFilter::default()
        };
        for doc_id in 0..4 {
            assert!(all.matches(&state.attributes, doc_id));
        }
    }

    #[test]
    fn attribute_filter_combines_with_status_and_bm25() {
        use browspriv_indexer::attributes::STATUS_RECRUITING;

        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "breast cancer young",
                "status": "RECRUITING", "sex": "FEMALE", "min_age": 18 * 365, "max_age": 45 * 365}),
            json!({"nct_id": "NCT00000002", "brief_title": "breast cancer open",
                "status": "RECRUITING", "sex": "ALL", "min_age": 18 * 365}),
            json!({"nct_id": "NCT00000003", "brief_title": "breast cancer young closed",
                "status": "COMPLETED", "sex": "ALL", "min_age": 18 * 365, "max_age": 45 * 365}),
            json!({"nct_id": "NCT00000004", "brief_title": "diabetes young",
                "status": "RECRUITING", "sex": "MALE", "min_age": 18 * 365, "max_age": 45 * 365}),
        ];
        let (_dir, state) = state_from_docs(&docs);

        let filter = AttributeFilter {
            status_mask: Some(1 << STATUS_RECRUITING),
            age_days: Some(30 * 365),
            sex: Some(SexFilter::Female),
            ..AttributeFilter::default()
        };
        let results =
            search_with_filter(&state, "breast cancer", 10, Some((filter, FilterMode::Pre)))
                .expect("search");
        let mut ids: Vec<&str> = results
            .iter()
            .map(|result| result.nct_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, ["NCT00000001", "NCT00000002"]);

        // The same query with only the age filter drops the 46+ trial.
        let older = AttributeFilter {
            age_days: Some(50 * 365),
            ..AttributeFilter::default()
        };
        let results =
            search_with_filter(&state, "breast cancer", 10, Some((older, FilterMode::Pre)))
                .expect("search");
        let ids: Vec<&str> = results
            .iter()
            .map(|result| result.nct_id.as_str())
            .collect();
        assert_eq!(ids, ["NCT00000002"], "only the open-ended trial reaches 50");
    }

    #[test]
    fn pre_and_post_attribute_filters_agree_with_age_and_sex() {
        use browspriv_indexer::attributes::STATUS_RECRUITING;

        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "breast cancer recruitment",
                "status": "RECRUITING", "sex": "FEMALE", "min_age": 18 * 365, "max_age": 45 * 365}),
            json!({"nct_id": "NCT00000002", "brief_title": "breast cancer open",
                "status": "RECRUITING", "sex": "ALL", "min_age": 18 * 365}),
            json!({"nct_id": "NCT00000003", "brief_title": "breast cancer completed",
                "status": "COMPLETED", "sex": "MALE", "min_age": 65 * 365}),
            json!({"nct_id": "NCT00000004", "brief_title": "breast screening",
                "status": "RECRUITING", "sex": "MALE", "max_age": 40 * 365}),
        ];
        let (_dir, state) = state_from_docs(&docs);

        let filter = AttributeFilter {
            status_mask: Some(1 << STATUS_RECRUITING),
            age_days: Some(30 * 365),
            sex: Some(SexFilter::Female),
            ..AttributeFilter::default()
        };
        for query in ["breast cancer", "breast", "screening"] {
            let pre = rank(&state, query, 10, Some((filter, FilterMode::Pre))).expect("rank");
            let post = rank(&state, query, 10, Some((filter, FilterMode::Post))).expect("rank");
            assert_eq!(pre, post, "query {query}");
            for (doc_id, _) in &pre {
                assert!(filter.matches(&state.attributes, *doc_id), "query {query}");
            }
        }
        let pre = rank(&state, "breast", 10, Some((filter, FilterMode::Pre))).expect("rank");
        assert_eq!(pre.len(), 2, "the female and the open recruiting trials");
    }

    #[test]
    fn per_field_contributions_sum_to_the_score() {
        let (_dir, state) = test_state();
        for query in ["breast cancer", "breast", "cancer"] {
            let results = search(&state, query, 10).expect("search");
            assert!(!results.is_empty(), "no results for {query}");
            for result in &results {
                let sum: f32 = result
                    .explanation
                    .terms
                    .iter()
                    .map(|term| term.contribution)
                    .sum();
                assert!(
                    (sum - result.score).abs() < 1e-4,
                    "{query}: explanation {sum} vs score {}",
                    result.score
                );
                for term in &result.explanation.terms {
                    assert!(term.tf > 0, "{query}: zero term frequency");
                    assert!(
                        Field::ALL.iter().any(|field| field.name() == term.field),
                        "{query}: unknown field {:?}",
                        term.field
                    );
                }
            }
        }
    }

    #[test]
    fn weighted_ranking_is_deterministic() {
        let (_dir, state) = test_state();
        let config = RankingConfig::default();
        let first = rank_with_ranking(&state, "breast cancer", 10, None, POST_FILTER_POOL, &config)
            .expect("rank");
        let second =
            rank_with_ranking(&state, "breast cancer", 10, None, POST_FILTER_POOL, &config)
                .expect("rank");
        assert_eq!(first, second);
        for pair in first.windows(2) {
            match pair[0].1.total_cmp(&pair[1].1) {
                std::cmp::Ordering::Greater => {}
                std::cmp::Ordering::Equal => {
                    assert!(pair[0].0 < pair[1].0, "ties break by document id");
                }
                std::cmp::Ordering::Less => panic!("ranking is not score-ordered: {pair:?}"),
            }
        }
    }

    #[test]
    fn higher_title_weight_changes_the_ranking() {
        // Doc 0 carries the term once in the title, doc 1 twice in the
        // summary. Equal weights favour doc 1 (tf 2 saturates above tf 1),
        // title weight 2 flips the pair.
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "asthma"}),
            json!({"nct_id": "NCT00000002", "summary": "asthma asthma"}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let ids = |config: &RankingConfig| -> Vec<u32> {
            rank_with_ranking(&state, "asthma", 10, None, POST_FILTER_POOL, config)
                .expect("rank")
                .into_iter()
                .map(|(doc_id, _)| doc_id)
                .collect()
        };
        assert_eq!(
            ids(&RankingConfig::uniform()),
            vec![1, 0],
            "at equal weight the summary term frequency wins"
        );
        assert_eq!(
            ids(&RankingConfig::parse("title=2").expect("weights")),
            vec![0, 1],
            "title weight 2 flips the pair"
        );
    }

    #[test]
    fn ranking_matches_the_engine_bm25f_reference() {
        let docs = vec![
            json!({
                "nct_id": "NCT00000001",
                "brief_title": "breast cancer screening",
                "summary": "breast imaging study",
            }),
            json!({
                "nct_id": "NCT00000002",
                "brief_title": "diabetes metformin",
                "summary": "breast cancer prevention",
            }),
            json!({
                "nct_id": "NCT00000003",
                "brief_title": "asthma care",
                "summary": "asthma and breast cancer",
            }),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let config = RankingConfig::default();
        let got = rank_with_ranking(&state, "breast cancer", 10, None, POST_FILTER_POOL, &config)
            .expect("rank");

        // Brute force: the engine's Bm25f over the same field texts.
        let mut index = InMemoryIndex::new();
        for (doc_id, doc) in docs.iter().enumerate() {
            let texts: Vec<(u8, String)> = Field::ALL
                .iter()
                .filter_map(|field| field.extract(doc).map(|text| (field.id(), text)))
                .collect();
            let fields: Vec<(u8, &str)> = texts
                .iter()
                .map(|(field, text)| (*field, text.as_str()))
                .collect();
            index.add_document_fields(u32::try_from(doc_id).expect("document id"), &fields);
        }
        let weights: Vec<f32> = Field::ALL
            .iter()
            .map(|field| config.weight(*field))
            .collect();
        let reference = Bm25f::new(&index, Bm25Params::default(), weights)
            .search(&["breast".to_owned(), "cancer".to_owned()], 10);

        let got_ids: Vec<u32> = got.iter().map(|(doc_id, _)| *doc_id).collect();
        let reference_ids: Vec<u32> = reference.iter().map(|doc| doc.doc_id).collect();
        assert_eq!(got_ids, reference_ids, "ranking order");
        for ((_, score), expected) in got.iter().zip(&reference) {
            assert!(
                (score - expected.score).abs() < 1e-5,
                "score {score} vs reference {}",
                expected.score
            );
        }
    }

    #[test]
    fn zero_weight_field_scores_nothing() {
        let (_dir, state) = test_state();
        let weighted = rank_with_ranking(
            &state,
            "breast",
            10,
            None,
            POST_FILTER_POOL,
            &RankingConfig::default(),
        )
        .expect("rank");
        let config = RankingConfig::parse("summary=0").expect("weights");
        let summary_off =
            rank_with_ranking(&state, "breast", 10, None, POST_FILTER_POOL, &config).expect("rank");
        let scores = |ranking: &[(u32, f32)]| -> Vec<f32> {
            ranking.iter().map(|(_, score)| *score).collect()
        };
        assert_ne!(
            scores(&weighted),
            scores(&summary_off),
            "disabling a field must change the score"
        );

        let explained = super::rank_candidates(
            &state,
            &browspriv_engine::parse_query("breast"),
            10,
            None,
            POST_FILTER_POOL,
            &config,
            None,
            None,
        )
        .expect("rank");
        let entries: Vec<&super::TermExplanation> =
            explained.explanations.values().flatten().collect();
        assert!(!entries.is_empty());
        assert!(
            entries
                .iter()
                .all(|entry| entry.field != Field::Summary.name()),
            "summary entries must be gone"
        );
    }

    #[test]
    fn concept_expansion_retrieves_synonyms_at_half_weight() {
        let docs =
            vec![json!({"nct_id": "NCT00000001", "brief_title": "Myocardial infarction outcomes"})];
        let (_dir, state) = state_from_docs(&docs);
        let dictionary = browspriv_engine::ConceptDictionary::from_tsv(&[
            "mesh\tMESH:D009203\tmyocardial infarction\theart attack\n",
        ])
        .expect("dictionary");
        let query = browspriv_engine::parse_query("heart attack");

        let plain = super::rank_candidates(
            &state,
            &query,
            10,
            None,
            super::POST_FILTER_POOL,
            &state.ranking,
            None,
            None,
        )
        .expect("rank");
        assert!(
            plain.candidates.is_empty(),
            "no document contains heart or attack"
        );

        let expanded = super::rank_candidates(
            &state,
            &query,
            10,
            None,
            super::POST_FILTER_POOL,
            &state.ranking,
            Some(&dictionary),
            None,
        )
        .expect("rank");
        assert_eq!(expanded.candidates.len(), 1);
        let entries = expanded
            .explanations
            .get(&expanded.candidates[0].0)
            .expect("explanation");
        assert!(entries.iter().any(|entry| {
            entry.term == "myocardial"
                && entry.weight == browspriv_engine::EXPANDED_WEIGHT
                && entry.contribution > 0.0
        }));
    }

    #[test]
    fn concept_expansion_does_not_duplicate_query_terms() {
        let dictionary = browspriv_engine::ConceptDictionary::from_tsv(&[
            "mesh\tMESH:D009203\tmyocardial infarction\tmyocardial infarction\n\
             mesh\tMESH:D009203\tmyocardial infarction\theart attack\n",
        ])
        .expect("dictionary");
        let parsed = browspriv_engine::parse_query("myocardial infarction");
        let mut specs = Vec::new();
        super::expand_term(
            "myocardial infarction",
            &super::ALL_FIELDS,
            false,
            false,
            &mut specs,
        );
        super::add_expansion_specs(&dictionary, &parsed, &mut specs);
        assert_eq!(
            specs
                .iter()
                .filter(|spec| spec.term == "myocardial")
                .count(),
            1,
            "an existing query term must not be added again: {specs:?}"
        );
        assert!(specs.iter().any(|spec| spec.term == "heart"
            && spec.weight == browspriv_engine::EXPANDED_WEIGHT
            && !spec.required
            && !spec.negated));
    }

    /// Deterministic corpus for the top-10 regression fixture: 200 trials
    /// whose titles and summaries repeat a small vocabulary, so common terms
    /// match most documents and the ranking has to prune.
    fn regression_corpus() -> Vec<serde_json::Value> {
        use serde_json::json;
        const CONDITIONS: [&str; 5] = [
            "breast cancer",
            "diabetes",
            "asthma",
            "breast cancer prevention",
            "lung cancer",
        ];
        const INTERVENTIONS: [&str; 6] = [
            "metformin",
            "tamoxifen",
            "placebo",
            "chemotherapy",
            "radiation",
            "immunotherapy",
        ];
        const PHASES: [&str; 3] = ["PHASE1", "PHASE2", "PHASE3"];
        const STATUSES: [&str; 3] = ["RECRUITING", "COMPLETED", "ACTIVE_NOT_RECRUITING"];
        (0..200_u64)
            .map(|i| {
                let seed = i
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let condition = CONDITIONS[usize::try_from((seed >> 33) % 5).unwrap_or(0)];
                let intervention = INTERVENTIONS[usize::try_from((seed >> 17) % 6).unwrap_or(0)];
                let phase = PHASES[usize::try_from((seed >> 29) % 3).unwrap_or(0)];
                let status = STATUSES[usize::try_from((seed >> 41) % 3).unwrap_or(0)];
                let repetitions = 1 + usize::try_from((seed >> 53) % 3).unwrap_or(0);
                json!({
                    "nct_id": format!("NCT{:08}", i + 1),
                    "brief_title": format!("{condition} study of {intervention} in adults"),
                    "summary": format!(
                        "{} A {phase} trial of {intervention} for {condition}.",
                        "breast cancer ".repeat(repetitions)
                    ),
                    "conditions": [condition],
                    "status": status,
                    "phase": phase,
                    "snapshot_date": "2026-12-06",
                })
            })
            .collect()
    }

    #[test]
    fn representative_query_keeps_its_top_10() {
        // Captured from the exhaustive scorer before the WAND/top-k rewrite:
        // the optimization must not change which documents come back, in
        // which order.
        let (_dir, state) = state_from_docs(&regression_corpus());
        let results = search(&state, "breast cancer", 10).expect("search");
        let ids: Vec<String> = results.iter().map(|result| result.nct_id.clone()).collect();
        assert_eq!(
            ids,
            vec![
                "NCT00000013",
                "NCT00000018",
                "NCT00000030",
                "NCT00000035",
                "NCT00000054",
                "NCT00000071",
                "NCT00000084",
                "NCT00000101",
                "NCT00000120",
                "NCT00000150",
            ]
        );
    }

    #[test]
    fn pruned_top_k_matches_exhaustive_ranking() {
        // A k at least as large as the corpus cannot prune, so it is the
        // exhaustive reference for the pruned k=10 path.
        let (_dir, state) = state_from_docs(&regression_corpus());
        for query in [
            "breast cancer",
            "diabetes metformin",
            "cancer prevention adults",
            "study",
            "breast cancer status:recruiting",
            "\"breast cancer\"",
        ] {
            let pruned = rank(&state, query, 10, None).expect("rank");
            let mut exhaustive = rank(&state, query, 200, None).expect("rank");
            exhaustive.truncate(10);
            assert_eq!(pruned, exhaustive, "query {query}");
        }
    }

    /// Deterministic LCG (MMIX constants), the workspace fuzz generator.
    struct Lcg(u64);

    impl Lcg {
        const fn new(seed: u64) -> Self {
            Self(seed)
        }

        fn next_u32(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(self.0 >> 32).expect("upper half fits u32")
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next_u32()).expect("u32 fits usize") % bound
        }
    }

    #[test]
    fn pruned_top_k_matches_exhaustive_ranking_with_and_without_filters() {
        const TERMS: [&str; 8] = [
            "breast",
            "cancer",
            "diabetes",
            "metformin",
            "study",
            "adults",
            "prevention",
            "placebo",
        ];
        // Status codes present in the corpus: ACTIVE_NOT_RECRUITING,
        // COMPLETED and RECRUITING.
        const STATUS_CODES: [u16; 3] = [1, 4, 8];

        let (_dir, state) = state_from_docs(&regression_corpus());
        let mut rng = Lcg::new(0x005E_EDF1_17E2_2026);
        for case in 0..200 {
            let query = (0..=rng.below(4))
                .map(|_| TERMS[rng.below(TERMS.len())])
                .collect::<Vec<&str>>()
                .join(" ");
            let filter = match rng.below(5) {
                0 | 1 => None,
                2 => Some((
                    AttributeFilter {
                        status_mask: Some(1 << STATUS_CODES[rng.below(STATUS_CODES.len())]),
                        ..AttributeFilter::default()
                    },
                    FilterMode::Pre,
                )),
                3 => Some((
                    AttributeFilter {
                        phase_mask: Some(1 << rng.below(4)),
                        ..AttributeFilter::default()
                    },
                    FilterMode::Pre,
                )),
                _ => Some((
                    AttributeFilter {
                        age_days: Some(u32::try_from(rng.below(40_000)).expect("fits u32")),
                        ..AttributeFilter::default()
                    },
                    FilterMode::Post,
                )),
            };
            // The same differential as the engine's, over the integrated
            // ranking path: a corpus-sized k cannot prune.
            let pruned = rank(&state, &query, 10, filter).expect("rank");
            let mut exhaustive = rank(&state, &query, 200, filter).expect("rank");
            exhaustive.truncate(10);
            assert_eq!(
                pruned, exhaustive,
                "case {case}: query {query:?}, filter {filter:?}"
            );
        }
    }

    #[test]
    fn rerank_off_keeps_the_previous_ranking() {
        let (_dir, state) = test_state();
        let previous = search_with_filter(&state, "breast cancer", 10, None).expect("search");
        let options = SearchOptions {
            rerank: false,
            expand: None,
            geo: None,
        };
        let plain =
            search_with_options(&state, "breast cancer", 10, None, options).expect("search");
        assert_eq!(previous, plain);
    }

    #[test]
    fn rerank_on_is_deterministic_and_score_ordered() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "breast cancer chemotherapy",
                "summary": "a long summary about breast cancer treatment and chemotherapy options"}),
            json!({"nct_id": "NCT00000002", "brief_title": "breast cancer", "summary": "short"}),
            json!({"nct_id": "NCT00000003", "brief_title": "breast cancer prevention",
                "summary": "prevention study"}),
        ];
        let (_dir, state) = state_from_docs_reranked(&docs, TEST_MODEL);
        let options = SearchOptions {
            rerank: true,
            expand: None,
            geo: None,
        };
        let first = search_with_options(&state, "breast cancer", 3, None, options).expect("search");
        let second =
            search_with_options(&state, "breast cancer", 3, None, options).expect("search");
        assert_eq!(first, second, "rerank must be deterministic");
        assert!(!first.is_empty());
        for pair in first.windows(2) {
            let left = pair[0]
                .explanation
                .reranker
                .as_ref()
                .expect("reranked")
                .score;
            let right = pair[1]
                .explanation
                .reranker
                .as_ref()
                .expect("reranked")
                .score;
            assert!(left >= right, "results must be reranker-score ordered");
        }
        for result in &first {
            let reranker = result.explanation.reranker.as_ref().expect("reranked");
            assert_eq!(result.score, reranker.score, "score is the ranking score");
            assert!(!reranker.top_features.is_empty());
            assert!(reranker.top_features.len() <= TOP_FEATURES);
            for feature in &reranker.top_features {
                assert!(!feature.name.is_empty());
            }
        }
    }

    #[test]
    fn rerank_keeps_only_the_best_k_of_the_pool() {
        let docs = (1..=20)
            .map(|i| {
                json!({
                    "nct_id": format!("NCT{i:08}"),
                    "brief_title": "breast cancer study",
                    "summary": "breast cancer summary ".repeat(i),
                })
            })
            .collect::<Vec<_>>();
        let (_dir, state) = state_from_docs_reranked(&docs, TEST_MODEL);
        let options = SearchOptions {
            rerank: true,
            expand: None,
            geo: None,
        };
        let results =
            search_with_options(&state, "breast cancer", 5, None, options).expect("search");
        assert_eq!(results.len(), 5);
        let pool = rank(&state, "breast cancer", 20, None).expect("rank");
        assert!(pool.len() > 5, "the pool must be wider than k");
    }

    #[test]
    fn rerank_features_follow_the_python_contract() {
        let (_dir, state) = test_state();
        assert_eq!(
            document_length(&state, 0),
            state.field_lengths[0].iter().sum::<u32>()
        );
        assert_eq!(
            query_terms("Breast-Cancer status:recruiting"),
            ["breast-cancer", "status", "recruiting"]
        );
        let entries = vec![
            super::TermExplanation {
                term: "breast".to_owned(),
                field: "brief_title".to_owned(),
                idf: 1.0,
                tf: 1,
                contribution: 2.0,
                weight: 1.0,
            },
            super::TermExplanation {
                term: "breast".to_owned(),
                field: "summary".to_owned(),
                idf: 1.0,
                tf: 1,
                contribution: 0.5,
                weight: 1.0,
            },
            super::TermExplanation {
                term: "expanded".to_owned(),
                field: "summary".to_owned(),
                idf: 1.0,
                tf: 1,
                contribution: 4.0,
                weight: 0.5,
            },
        ];
        assert_eq!(
            term_contributions(&entries),
            vec![("breast".to_owned(), 2.5)],
            "fields sum per term and expansions are left out"
        );
    }

    #[test]
    fn per_request_expansion_override_wins_over_the_default() {
        assert!(expand_enabled_with(Some(true)));
        assert!(!expand_enabled_with(Some(false)));
        assert!(expand_dictionary_with(Some(false)).is_none());
    }

    #[test]
    fn sort_reorders_the_pool_by_attribute() {
        let docs = vec![
            json!({"nct_id": "NCT00000001", "brief_title": "breast cancer",
                "start_date": "2020-01-01", "enrollment": 10}),
            json!({"nct_id": "NCT00000002", "brief_title": "breast cancer",
                "start_date": "2024-06-01", "enrollment": 300}),
            json!({"nct_id": "NCT00000003", "brief_title": "breast cancer"}),
            json!({"nct_id": "NCT00000004", "brief_title": "breast cancer",
                "start_date": "2022-03-01", "enrollment": 50}),
        ];
        let (_dir, state) = state_from_docs(&docs);
        let pool = search(&state, "breast cancer", 10).expect("search");
        assert_eq!(pool.len(), 4);

        let ids = |results: &[super::SearchResult]| {
            results
                .iter()
                .map(|result| result.nct_id.clone())
                .collect::<Vec<_>>()
        };
        let by_date = sort_results(&state, pool.clone(), SortOrder::StartDate);
        assert_eq!(
            ids(&by_date),
            ["NCT00000002", "NCT00000004", "NCT00000001", "NCT00000003"],
            "newest first, missing date last"
        );
        let by_enrollment = sort_results(&state, pool.clone(), SortOrder::Enrollment);
        assert_eq!(
            ids(&by_enrollment),
            ["NCT00000002", "NCT00000004", "NCT00000001", "NCT00000003"],
            "largest first, missing enrollment last"
        );
        assert_eq!(
            sort_results(&state, pool.clone(), SortOrder::Relevance),
            pool,
            "relevance is the identity"
        );
        // Stable: equal keys keep the relevance order.
        let by_date_again = sort_results(&state, pool.clone(), SortOrder::StartDate);
        assert_eq!(by_date, by_date_again);
    }
}
