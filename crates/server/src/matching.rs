//! Patient-profile matching over the parsed rules.
//!
//! One request searches the index for candidate trials, evaluates each
//! candidate's rule set against the profile and groups the explained results.
//! The profile lives in memory for the duration of the request only. The
//! single log line emitted per request is produced by [`audit_line`] from
//! counts and timing, never from profile text (PRD sections 7.6, 7.7 and 14,
//! `docs/safety.md` section 3).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::Instant;

use browspriv_eligibility::{
    Criterion, LabValue, MAY_BE_ELIGIBLE_WORDING, MatchConfig, PatientProfile, Relevance,
    RelevanceConfig, Sex, TrialText, Verdict, evaluate_ruleset, explain, score_relevance,
};
use serde::{Deserialize, Serialize};

use crate::SAFETY_STATEMENT;
use crate::brief::ResultBrief;
use crate::profile::{self, ExtractedField};
use crate::search::{self, SearchError};
use crate::state::AppState;

/// Results per group when `k` is not given.
pub const DEFAULT_MATCH_K: usize = 50;

/// Maximum results per group.
pub const MAX_MATCH_K: usize = 200;

/// Maximum accepted request body size: 8 KiB.
pub const MAX_MATCH_BODY_BYTES: usize = 8 * 1024;

/// Error message for a request with neither explicit `nct_ids` nor any free
/// text field (`conditions`, `medications`, `notes`).
pub const MISSING_SEARCH_TEXT_ERROR: &str = "provide conditions, medications, or notes, or an explicit nct_ids list; a match needs text to find candidate trials";

/// Sex as accepted by the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SexInput {
    /// Female.
    Female,
    /// Male.
    Male,
    /// Any other recorded value.
    Other,
}

/// Ordering of the results inside each verdict group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RankBy {
    /// Disease/gene relevance, descending. The measured ranking signal: on
    /// TREC-PM 2019 it orders results at nDCG@10 0.52 against 0.13 for the
    /// verdict order (`docs/benchmarks/eligibility-trec-pm.md`).
    #[default]
    Relevance,
    /// Search score descending, the pre-ranker order. Kept so a client that
    /// pinned the old ordering keeps it.
    Verdict,
}

impl RankBy {
    /// Wire name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Verdict => "verdict",
        }
    }
}

impl From<SexInput> for Sex {
    fn from(raw: SexInput) -> Self {
        match raw {
            SexInput::Female => Self::Female,
            SexInput::Male => Self::Male,
            SexInput::Other => Self::Other,
        }
    }
}

/// One laboratory value in the request body.
#[derive(Deserialize)]
pub struct LabInput {
    /// Analyte name (`creatinine`).
    pub name: String,
    /// Measured value.
    pub value: f64,
    /// Unit as entered (`mg/dL`).
    pub unit: String,
}

impl From<&LabInput> for LabValue {
    fn from(raw: &LabInput) -> Self {
        Self {
            name: raw.name.clone(),
            value: raw.value,
            unit: raw.unit.clone(),
        }
    }
}

/// Body of `POST /api/v1/match`.
///
/// Every field is optional: missing information makes criteria unknown, and
/// unknown criteria never exclude a trial. The `Debug` implementation is
/// redacted so the profile can never reach a log through `{:?}`.
#[derive(Deserialize)]
pub struct MatchRequest {
    /// Age in whole years.
    pub age_years: Option<u8>,
    /// Sex, when provided.
    pub sex: Option<SexInput>,
    /// Known conditions, free text.
    #[serde(default)]
    pub conditions: Vec<String>,
    /// Current and past medications, free text.
    #[serde(default)]
    pub medications: Vec<String>,
    /// Known molecular biomarkers, free text (`EGFR T790M`, `BRAF V600E`).
    #[serde(default)]
    pub biomarkers: Vec<String>,
    /// A few laboratory values.
    #[serde(default)]
    pub labs: Vec<LabInput>,
    /// ECOG performance status.
    pub performance_status: Option<u8>,
    /// Pregnancy status.
    pub pregnant: Option<bool>,
    /// Free-text notes. They are the candidate-search text and the source of
    /// the extracted profile fields, never logged.
    #[serde(default)]
    pub notes: String,
    /// Trials to evaluate instead of searching. Required when the request has
    /// no free text (`conditions`, `medications`, `notes`); when present, it
    /// is the candidate set.
    pub nct_ids: Option<Vec<String>>,
    /// Results per group, default [`DEFAULT_MATCH_K`], capped at
    /// [`MAX_MATCH_K`].
    pub k: Option<usize>,
    /// Order inside each verdict group: `relevance` (default) or `verdict`
    /// (the pre-ranker search-score order).
    #[serde(default)]
    pub rank_by: RankBy,
}

impl fmt::Debug for MatchRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MatchRequest")
            .field("age_years", &self.age_years)
            .field("sex", &self.sex)
            .field("conditions", &self.conditions.len())
            .field("medications", &self.medications.len())
            .field("biomarkers", &self.biomarkers.len())
            .field("labs", &self.labs.len())
            .field("performance_status", &self.performance_status)
            .field("pregnant", &self.pregnant)
            .field(
                "notes",
                &if self.notes.is_empty() {
                    "empty"
                } else {
                    "[redacted]"
                },
            )
            .field("nct_ids", &self.nct_ids.as_ref().map(Vec::len))
            .field("k", &self.k)
            .field("rank_by", &self.rank_by)
            .finish()
    }
}

impl MatchRequest {
    /// Builds the profile from the explicit request fields only.
    ///
    /// The extracted fields are merged on top by
    /// [`ExtractedProfile::merge`](crate::profile::ExtractedProfile::merge):
    /// explicit values win on conflict. Everything stays in memory.
    fn profile(&self) -> PatientProfile {
        PatientProfile {
            age_days: self.age_years.map(|years| u32::from(years) * 365),
            sex: self.sex.map(Sex::from),
            conditions: self.conditions.clone(),
            medications: self.medications.clone(),
            biomarkers: self.biomarkers.clone(),
            labs: self.labs.iter().map(LabValue::from).collect(),
            performance_status: self.performance_status,
            pregnant: self.pregnant,
            notes: self.notes.clone(),
        }
    }

    /// Text the candidate search runs on: conditions, medications and notes.
    fn query_text(&self) -> String {
        let parts = self
            .conditions
            .iter()
            .chain(&self.medications)
            .map(String::as_str)
            .chain(std::iter::once(self.notes.as_str()))
            .filter(|part| !part.trim().is_empty());
        parts.collect::<Vec<_>>().join(" ")
    }

    /// True when the request carries at least one non-blank condition,
    /// medication or note.
    fn has_search_text(&self) -> bool {
        !self.query_text().is_empty()
    }

    /// Checks the candidate-source contract: explicit `nct_ids`, or at least
    /// one non-blank free-text field. A request with neither has no candidate
    /// set and must not fall back to evaluating every ruleset in the index.
    ///
    /// # Errors
    ///
    /// Returns [`MatchError::MissingSearchText`] when the request has neither
    /// explicit `nct_ids` nor free text.
    fn validate(&self) -> Result<(), MatchError> {
        if self.nct_ids.is_none() && !self.has_search_text() {
            Err(MatchError::MissingSearchText)
        } else {
            Ok(())
        }
    }
}

/// Why a match request could not be answered.
#[derive(Debug)]
pub enum MatchError {
    /// The request named neither explicit `nct_ids` nor any free text
    /// (`conditions`, `medications`, `notes`), so there is no candidate set
    /// to search.
    MissingSearchText,
    /// The candidate search failed while scoring the request text.
    Search(SearchError),
}

impl fmt::Display for MatchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSearchText => formatter.write_str(MISSING_SEARCH_TEXT_ERROR),
            Self::Search(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for MatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Search(error) => Some(error),
            Self::MissingSearchText => None,
        }
    }
}

impl From<SearchError> for MatchError {
    fn from(error: SearchError) -> Self {
        Self::Search(error)
    }
}

/// One criterion's structured explanation, beside its rendered line.
#[derive(Debug, Serialize)]
pub struct CriterionExplanation {
    /// Rendered one-line explanation, unchanged from earlier versions.
    pub line: String,
    /// Original criterion text from the rule set.
    pub text: String,
    /// Criterion kind, on-disk spelling (`age`, `lab_value`, ...).
    pub kind: &'static str,
}

/// Disease/gene relevance of one match, the ordering signal.
#[derive(Debug, Serialize)]
pub struct RelevanceBlock {
    /// Score in `[0, 1]`: `0.6 * disease + 0.4 * gene`, capped when the trial
    /// restricts sex or age away from the patient.
    pub score: f32,
    /// Whether the pair is on target for this patient (score at or above the
    /// configured cut, 0.45 by default).
    pub on_target: bool,
    /// Disease component: level, the strand it came from, the trial condition
    /// and the matched tokens.
    pub disease: DiseaseBlock,
    /// Gene component: level, symbol and variant.
    pub gene: GeneBlock,
    /// `compatible`, `unknown` or `incompatible`.
    pub demographic: &'static str,
    /// One-sentence explanation built from trial-side facts only.
    pub why: String,
}

/// Disease component of a [`RelevanceBlock`].
#[derive(Debug, Serialize)]
pub struct DiseaseBlock {
    /// `exact`, `more_specific`, `more_general`, `partial` or `none`.
    pub level: &'static str,
    /// `condition`, `title`, `summary`, `eligibility` or `none`.
    pub strand: &'static str,
    /// The trial condition the match came from.
    pub condition: Option<String>,
    /// Patient disease tokens found in the matching strand.
    pub matched: Vec<String>,
}

/// Gene component of a [`RelevanceBlock`].
#[derive(Debug, Serialize)]
pub struct GeneBlock {
    /// `exact`, `gene_only`, `variant_only` or `none`.
    pub level: &'static str,
    /// Gene symbol the patient's biomarker named.
    pub symbol: Option<String>,
    /// Variant the patient's biomarker named.
    pub variant: Option<String>,
}

impl From<&Relevance> for RelevanceBlock {
    fn from(relevance: &Relevance) -> Self {
        Self {
            score: relevance.score,
            on_target: relevance.on_target,
            disease: DiseaseBlock {
                level: relevance.disease.level.as_str(),
                strand: relevance.disease.strand,
                condition: relevance.disease.condition.clone(),
                matched: relevance.disease.matched.clone(),
            },
            gene: GeneBlock {
                level: relevance.gene.level.as_str(),
                symbol: relevance.gene.symbol.clone(),
                variant: relevance.gene.variant.clone(),
            },
            demographic: relevance.demographic.as_str(),
            why: relevance.why.clone(),
        }
    }
}

/// Registry fields the relevance scorer reads, parsed from the store record.
#[derive(Debug, Default, Deserialize)]
struct TrialFields {
    /// Brief title.
    brief_title: Option<String>,
    /// Summary.
    summary: Option<String>,
    /// Eligibility text.
    eligibility_text: Option<String>,
    /// Structured conditions.
    #[serde(default)]
    conditions: Vec<String>,
    /// Sex restriction.
    sex: Option<String>,
    /// Minimum age in days.
    min_age: Option<u32>,
    /// Maximum age in days.
    max_age: Option<u32>,
}

/// Parses the relevance fields out of one store record.
fn trial_fields(record: &str) -> Option<TrialFields> {
    serde_json::from_str(record).ok()
}

/// Scores a trial for `profile` from its stored record text.
fn relevance_of(
    profile: &PatientProfile,
    record: Option<&str>,
    fallback_title: &str,
    config: &RelevanceConfig,
) -> Relevance {
    let fields = record.and_then(trial_fields).unwrap_or_default();
    let title = fields
        .brief_title
        .as_deref()
        .filter(|title| !title.is_empty())
        .unwrap_or(fallback_title);
    let trial = TrialText {
        title,
        summary: fields.summary.as_deref().unwrap_or_default(),
        eligibility: fields.eligibility_text.as_deref().unwrap_or_default(),
        conditions: &fields.conditions,
        sex: fields.sex.as_deref(),
        min_age_days: fields.min_age,
        max_age_days: fields.max_age,
    };
    score_relevance(profile, &trial, config)
}

/// One grouped match result.
#[derive(Serialize)]
pub struct MatchEntry {
    /// ClinicalTrials.gov identifier.
    pub nct_id: String,
    /// Brief registry title.
    pub title: String,
    /// Structured result-card fields, or null when the stored record cannot
    /// be read.
    pub brief: Option<ResultBrief>,
    /// `likely_eligible`, `possibly_eligible` or `likely_ineligible`.
    pub verdict: &'static str,
    /// Criteria that could not be decided from the profile.
    pub unknown_count: usize,
    /// Criteria that counted against the trial.
    pub violated_count: usize,
    /// True when counting violations existed but the safety gate withheld
    /// `likely_ineligible` because none came from a confident age, sex,
    /// pregnancy or lab-value criterion.
    pub exclusion_suppressed: bool,
    /// One structured explanation per criterion, in rule-set order.
    pub explanation: Vec<CriterionExplanation>,
    /// Disease/gene relevance, the ordering signal inside the group.
    pub relevance: RelevanceBlock,
    /// Safety statement.
    pub safety: &'static str,
}

/// Grouped response of `POST /api/v1/match`.
#[derive(Serialize)]
pub struct MatchResponse {
    /// No criterion counted against the trial and few are unknown.
    pub likely_eligible: Vec<MatchEntry>,
    /// No counting violation, many unknowns, or a counting violation that the
    /// safety gate refused to turn into `likely_ineligible`.
    pub possibly_eligible: Vec<MatchEntry>,
    /// At least one confident age, sex, pregnancy or lab-value violation.
    pub likely_ineligible: Vec<MatchEntry>,
    /// Fields recognised in `notes`, with source span and confidence.
    pub extracted: Vec<ExtractedField>,
    /// Ordering used inside each verdict group.
    pub rank_by: &'static str,
    /// The only affirmative sentence the API may produce.
    pub wording: &'static str,
    /// Safety statement.
    pub safety: &'static str,
    /// Wall-clock time spent on the request.
    pub took_ms: u64,
}

/// Result of one match request plus the metadata the audit line needs.
pub struct MatchOutcome {
    /// Grouped, explained results.
    pub response: MatchResponse,
    /// Number of candidate trials that were evaluated.
    pub evaluated: usize,
    /// Effective per-group result cap.
    pub k: usize,
}

impl MatchOutcome {
    /// Empty outcome with every group present.
    fn empty(k: usize) -> Self {
        Self {
            response: MatchResponse {
                likely_eligible: Vec::new(),
                possibly_eligible: Vec::new(),
                likely_ineligible: Vec::new(),
                extracted: Vec::new(),
                rank_by: RankBy::default().as_str(),
                wording: MAY_BE_ELIGIBLE_WORDING,
                safety: SAFETY_STATEMENT,
                took_ms: 0,
            },
            evaluated: 0,
            k,
        }
    }
}

/// The only log line a match request produces.
///
/// It carries counts and timing only, so profile text cannot reach the logs.
#[must_use]
pub fn audit_line(outcome: &MatchOutcome) -> String {
    format!(
        "match: trials={} k={} took_ms={}",
        outcome.evaluated, outcome.k, outcome.response.took_ms
    )
}

/// Position of a verdict in the response grouping order.
fn verdict_rank(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::LikelyEligible => 0,
        Verdict::PossiblyEligible => 1,
        Verdict::LikelyIneligible => 2,
    }
}

/// Wire name of a verdict.
fn verdict_key(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::LikelyEligible => "likely_eligible",
        Verdict::PossiblyEligible => "possibly_eligible",
        Verdict::LikelyIneligible => "likely_ineligible",
    }
}

/// Elapsed milliseconds, saturating.
fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Scores of the top `k` search hits for `query`, keyed by NCT id.
fn search_scores(
    state: &AppState,
    query: &str,
    k: usize,
) -> Result<HashMap<String, f32>, SearchError> {
    Ok(search::search(state, query, k)?
        .into_iter()
        .map(|hit| (hit.nct_id, hit.score))
        .collect())
}

/// Candidate NCT ids, deduplicated, and their search scores.
///
/// With explicit `nct_ids` the listed trials that have rules are evaluated
/// and their scores come from the search (zero when absent from the top
/// results). Without them the search result set is the candidate set; the
/// request contract guarantees `query` is non-empty in that case.
fn candidates(
    state: &AppState,
    request: &MatchRequest,
    query: &str,
    k: usize,
) -> Result<(Vec<String>, HashMap<String, f32>), SearchError> {
    if let Some(ids) = &request.nct_ids {
        let scores = if query.is_empty() {
            HashMap::new()
        } else {
            search_scores(state, query, MAX_MATCH_K)?
        };
        let mut seen = HashSet::new();
        let ids = ids
            .iter()
            .filter(|id| state.rules.contains_key(*id) && seen.insert((*id).clone()))
            .cloned()
            .collect();
        return Ok((ids, scores));
    }
    let hits = search::search(state, query, k)?;
    let scores = hits
        .iter()
        .map(|hit| (hit.nct_id.clone(), hit.score))
        .collect();
    Ok((hits.into_iter().map(|hit| hit.nct_id).collect(), scores))
}

/// Evaluates every candidate, scores its disease/gene relevance and sorts by
/// verdict, then by the requested ordering (relevance or search score) and NCT
/// id.
fn ranked(
    state: &AppState,
    profile: &PatientProfile,
    scores: &HashMap<String, f32>,
    candidates: Vec<String>,
    rank_by: RankBy,
    relevance_config: &RelevanceConfig,
) -> Vec<(Verdict, f32, f32, MatchEntry)> {
    let config = MatchConfig::default();
    let mut ranked = Vec::with_capacity(candidates.len());
    for nct_id in candidates {
        let Some(rules) = state.rules.get(&nct_id) else {
            continue;
        };
        let Some(meta) = state.trial_meta(&nct_id) else {
            continue;
        };
        let trial = evaluate_ruleset(rules, profile, &config);
        let criteria: HashMap<u32, &Criterion> = rules
            .criteria
            .iter()
            .map(|criterion| (criterion.id, criterion))
            .collect();
        let explanation: Vec<CriterionExplanation> = explain(&trial)
            .criterion_lines
            .into_iter()
            .zip(&trial.reasons)
            .map(|(line, evaluation)| CriterionExplanation {
                line,
                text: criteria
                    .get(&evaluation.criterion_id)
                    .map_or_default(|criterion| criterion.text.clone()),
                kind: crate::rules::kind_name(evaluation.kind),
            })
            .collect();
        let title = meta.brief_title.clone().unwrap_or_default();
        // One record read per candidate serves both the brief and relevance.
        let record = state.record(&nct_id).ok().flatten();
        let brief = record
            .as_deref()
            .and_then(ResultBrief::from_record_text)
            .map(|brief| brief.with_rules(Some(rules)));
        let relevance = relevance_of(profile, record.as_deref(), &title, relevance_config);
        ranked.push((
            trial.verdict,
            scores.get(&nct_id).copied().unwrap_or(0.0),
            relevance.score,
            MatchEntry {
                nct_id,
                title,
                brief,
                verdict: verdict_key(trial.verdict),
                unknown_count: trial.unknown_count,
                violated_count: trial.violated_count,
                exclusion_suppressed: trial.suppressed_ineligible,
                explanation,
                relevance: RelevanceBlock::from(&relevance),
                safety: SAFETY_STATEMENT,
            },
        ));
    }
    ranked.sort_by(|left, right| {
        let verdict_order = verdict_rank(left.0).cmp(&verdict_rank(right.0));
        let within = match rank_by {
            RankBy::Relevance => right.2.total_cmp(&left.2),
            RankBy::Verdict => right.1.total_cmp(&left.1),
        };
        verdict_order
            .then(within)
            .then_with(|| right.1.total_cmp(&left.1))
            .then_with(|| left.3.nct_id.cmp(&right.3.nct_id))
    });
    ranked
}

/// Splits the sorted entries into the three response groups, capping each at
/// `k`.
fn group(
    ranked: Vec<(Verdict, f32, f32, MatchEntry)>,
    k: usize,
) -> (Vec<MatchEntry>, Vec<MatchEntry>, Vec<MatchEntry>) {
    let mut likely = Vec::new();
    let mut possibly = Vec::new();
    let mut ineligible = Vec::new();
    for (verdict, _, _, entry) in ranked {
        let group = match verdict {
            Verdict::LikelyEligible => &mut likely,
            Verdict::PossiblyEligible => &mut possibly,
            Verdict::LikelyIneligible => &mut ineligible,
        };
        if group.len() < k {
            group.push(entry);
        }
    }
    (likely, possibly, ineligible)
}

/// Matches `request` against the rules loaded in `state`.
///
/// The profile is the explicit request fields with the fields extracted from
/// `notes` merged underneath (explicit wins on conflict, see
/// [`ExtractedProfile::merge`](crate::profile::ExtractedProfile::merge)); the
/// response reports what was extracted so the UI can show and correct it.
///
/// # Errors
///
/// Returns [`MatchError::MissingSearchText`] when the request names neither
/// explicit `nct_ids` nor any free text, and [`MatchError::Search`] when a
/// segment posting list is malformed while scoring the candidate search.
pub fn run_match(state: &AppState, request: &MatchRequest) -> Result<MatchOutcome, MatchError> {
    run_match_with_config(state, request, &RelevanceConfig::default())
}

/// [`run_match`] with an explicit relevance configuration.
///
/// The defaults are the measured weights; a caller that needs different
/// weights (a re-weighting experiment, an A/B) passes its own
/// [`RelevanceConfig`] here.
///
/// # Errors
///
/// Returns [`MatchError::MissingSearchText`] when the request names neither
/// explicit `nct_ids` nor any free text, and [`MatchError::Search`] when a
/// segment posting list is malformed while scoring the candidate search.
pub fn run_match_with_config(
    state: &AppState,
    request: &MatchRequest,
    relevance_config: &RelevanceConfig,
) -> Result<MatchOutcome, MatchError> {
    request.validate()?;
    let started = Instant::now();
    let k = request.k.unwrap_or(DEFAULT_MATCH_K).min(MAX_MATCH_K);
    let extracted = profile::extract(&request.notes);
    let merged = extracted.merge(&request.profile());
    let mut outcome = MatchOutcome::empty(k);
    outcome.response.rank_by = request.rank_by.as_str();
    outcome.response.extracted = extracted.fields();
    if k > 0 {
        let query = request.query_text();
        let (candidate_ids, scores) = candidates(state, request, &query, k)?;
        let ranked = ranked(
            state,
            &merged,
            &scores,
            candidate_ids,
            request.rank_by,
            relevance_config,
        );
        outcome.evaluated = ranked.len();
        let (likely, possibly, ineligible) = group(ranked, k);
        outcome.response.likely_eligible = likely;
        outcome.response.possibly_eligible = possibly;
        outcome.response.likely_ineligible = ineligible;
    }
    outcome.response.took_ms = elapsed_ms(started);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::{
        MISSING_SEARCH_TEXT_ERROR, MatchError, MatchRequest, audit_line, run_match,
        run_match_with_config,
    };
    use crate::fixtures::test_state;
    use browspriv_eligibility::RelevanceConfig;

    fn request(value: serde_json::Value) -> MatchRequest {
        serde_json::from_value(value).expect("request")
    }

    #[test]
    fn debug_is_redacted() {
        let request = request(serde_json::json!({
            "notes": "PRIVACY_MARKER_7f3a",
            "conditions": ["PRIVACY_MARKER_7f3a"],
            "labs": [{"name": "PRIVACY_MARKER_7f3a", "value": 1.0, "unit": "mg/dL"}],
        }));
        let debug = format!("{request:?}");
        assert!(!debug.contains("PRIVACY_MARKER_7f3a"), "{debug}");
        assert!(debug.contains("[redacted]"), "{debug}");
    }

    #[test]
    fn audit_line_carries_counts_only() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({ "notes": "PRIVACY_MARKER_7f3a" }));
        let outcome = run_match(&state, &request).expect("match");
        let line = audit_line(&outcome);
        assert!(!line.contains("PRIVACY_MARKER_7f3a"), "{line}");
        assert!(line.starts_with("match: trials="), "{line}");
    }

    #[test]
    fn zero_k_returns_empty_groups() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({ "k": 0, "notes": "breast cancer" }));
        let outcome = run_match(&state, &request).expect("match");
        assert_eq!(outcome.evaluated, 0);
        assert!(outcome.response.likely_eligible.is_empty());
        assert!(outcome.response.possibly_eligible.is_empty());
        assert!(outcome.response.likely_ineligible.is_empty());
    }

    #[test]
    fn explicit_nct_ids_limit_the_candidates() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000002", "NCT00000002", "NCT99999999"],
            "conditions": ["breast cancer"],
        }));
        let outcome = run_match(&state, &request).expect("match");
        assert_eq!(outcome.evaluated, 1);
        let all: Vec<&str> = outcome
            .response
            .likely_eligible
            .iter()
            .chain(&outcome.response.possibly_eligible)
            .chain(&outcome.response.likely_ineligible)
            .map(|entry| entry.nct_id.as_str())
            .collect();
        assert_eq!(all, vec!["NCT00000002"]);
    }

    #[test]
    fn notes_are_extracted_into_the_profile_before_matching() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000001"],
            "notes": "45 year old",
        }));
        let outcome = run_match(&state, &request).expect("match");

        let extracted = serde_json::to_value(&outcome.response.extracted).expect("extracted json");
        assert_eq!(extracted[0]["field"], "age");
        assert_eq!(extracted[0]["value"], "45");
        assert_eq!(extracted[0]["span"], serde_json::json!([0, 11]));
        assert!(extracted[0]["confidence"].as_f64().unwrap_or_default() > 0.0);

        let entry = outcome
            .response
            .likely_eligible
            .iter()
            .chain(&outcome.response.possibly_eligible)
            .find(|entry| entry.nct_id == "NCT00000001")
            .expect("NCT00000001 evaluated");
        assert!(
            entry
                .explanation
                .iter()
                .any(|explained| explained.line.contains("[Age] Satisfied")
                    && explained.line.contains("age_days")),
            "{:?}",
            entry.explanation
        );
    }

    #[test]
    fn explicit_fields_win_over_extracted_ones() {
        let (_dir, state) = test_state();
        let notes_only = request(serde_json::json!({
            "nct_ids": ["NCT00000001"],
            "notes": "pregnant",
        }));
        let outcome = run_match(&state, &notes_only).expect("match");
        assert!(
            outcome
                .response
                .likely_ineligible
                .iter()
                .any(|entry| entry.nct_id == "NCT00000001"),
            "the pregnancy exclusion should exclude when notes say pregnant"
        );

        let explicit = request(serde_json::json!({
            "nct_ids": ["NCT00000001"],
            "notes": "pregnant",
            "pregnant": false,
        }));
        let outcome = run_match(&state, &explicit).expect("match");
        assert!(
            !outcome
                .response
                .likely_ineligible
                .iter()
                .any(|entry| entry.nct_id == "NCT00000001"),
            "the explicit value must win over the extracted one"
        );
        // The extraction is still reported even when the explicit value wins.
        let extracted = serde_json::to_value(&outcome.response.extracted).expect("json");
        assert!(extracted.as_array().is_some_and(|fields| {
            fields
                .iter()
                .any(|field| field["field"] == "pregnant" && field["value"] == "true")
        }));
    }

    #[test]
    fn ties_break_by_nct_id() {
        let (_dir, state) = test_state();
        // Explicit candidates with no search text: every candidate scores 0,
        // so each group is ordered by NCT id alone.
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000001", "NCT00000002", "NCT00000003"],
            "sex": "female",
            "labs": [{"name": "creatinine", "value": 1.0, "unit": "mg/dL"}],
        }));
        let outcome = run_match(&state, &request).expect("match");
        for group in [
            &outcome.response.likely_eligible,
            &outcome.response.possibly_eligible,
            &outcome.response.likely_ineligible,
        ] {
            let ids: Vec<&str> = group.iter().map(|entry| entry.nct_id.as_str()).collect();
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            assert_eq!(ids, sorted);
        }
    }

    #[test]
    fn structured_only_request_without_nct_ids_is_rejected() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({
            "age_years": 45,
            "sex": "female",
            "biomarkers": ["EGFR T790M"],
            "labs": [{"name": "creatinine", "value": 1.0, "unit": "mg/dL"}],
            "performance_status": 1,
            "pregnant": false,
        }));
        let Err(error) = run_match(&state, &request) else {
            panic!("a structured-only request must be rejected before matching");
        };
        assert!(matches!(error, MatchError::MissingSearchText), "{error:?}");
        assert_eq!(error.to_string(), MISSING_SEARCH_TEXT_ERROR);
    }

    #[test]
    fn blank_free_text_does_not_satisfy_the_text_requirement() {
        let (_dir, state) = test_state();
        for value in [
            serde_json::json!({ "conditions": ["  ", ""], "medications": ["\t"] }),
            serde_json::json!({ "notes": "   \n" }),
            serde_json::json!({ "conditions": [], "notes": "" }),
        ] {
            let request = request(value);
            let Err(error) = run_match(&state, &request) else {
                panic!("blank free text must not reach the candidate set");
            };
            assert!(matches!(error, MatchError::MissingSearchText), "{error:?}");
        }
    }

    #[test]
    fn explicit_nct_ids_alone_are_enough() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({ "nct_ids": ["NCT00000001"] }));
        let outcome = run_match(&state, &request).expect("match");
        assert_eq!(outcome.evaluated, 1);
    }

    /// Docs for the relevance-ordering tests: two breast-cancer trials, one of
    /// which names the patient's gene.
    fn relevance_docs() -> Vec<serde_json::Value> {
        vec![
            serde_json::json!({
                "nct_id": "NCT00000901",
                "brief_title": "Breast cancer trial with BRCA1 mutation",
                "summary": "A study of chemotherapy in breast cancer with BRCA1.",
                "conditions": ["Breast Cancer"],
                "status": "RECRUITING",
                "snapshot_date": "2026-12-06",
            }),
            serde_json::json!({
                "nct_id": "NCT00000902",
                "brief_title": "Breast cancer supportive care",
                "summary": "Supportive care in breast cancer.",
                "conditions": ["Breast Cancer"],
                "status": "RECRUITING",
                "snapshot_date": "2026-12-06",
            }),
        ]
    }

    /// Empty rule sets give every doc the same verdict, so ordering is decided
    /// by the ranker alone.
    fn relevance_rules() -> Vec<serde_json::Value> {
        relevance_docs()
            .iter()
            .map(|doc| {
                serde_json::json!({
                    "trial_nct": doc["nct_id"],
                    "criteria": [],
                })
            })
            .collect()
    }

    #[test]
    fn each_entry_carries_a_relevance_block() {
        let (_dir, state) = test_state();
        let request = request(serde_json::json!({
            "conditions": ["breast cancer"],
            "biomarkers": ["BRCA1"],
        }));
        let outcome = run_match(&state, &request).expect("match");
        let entries: Vec<_> = outcome
            .response
            .likely_eligible
            .iter()
            .chain(&outcome.response.possibly_eligible)
            .chain(&outcome.response.likely_ineligible)
            .collect();
        assert!(!entries.is_empty());
        for entry in entries {
            assert!(
                (0.0..=1.0).contains(&entry.relevance.score),
                "{}",
                entry.relevance.score
            );
            assert_ne!(entry.relevance.why, "");
            assert_eq!(outcome.response.rank_by, "relevance");
        }
    }

    #[test]
    fn relevance_orders_within_a_verdict_group() {
        let (_dir, state) =
            crate::fixtures::state_from_docs_and_rules(&relevance_docs(), &relevance_rules());
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000901", "NCT00000902"],
            "conditions": ["breast cancer"],
            "biomarkers": ["BRCA1"],
            "notes": "supportive care",
        }));
        let outcome = run_match(&state, &request).expect("match");
        let ids: Vec<&str> = outcome
            .response
            .likely_eligible
            .iter()
            .map(|entry| entry.nct_id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["NCT00000901", "NCT00000902"],
            "the gene-matching trial must rank first"
        );
        assert!(
            outcome.response.likely_eligible[0].relevance.score
                > outcome.response.likely_eligible[1].relevance.score
        );
    }

    #[test]
    fn rank_by_verdict_keeps_the_search_order() {
        let (_dir, state) =
            crate::fixtures::state_from_docs_and_rules(&relevance_docs(), &relevance_rules());
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000901", "NCT00000902"],
            "conditions": ["breast cancer"],
            "biomarkers": ["BRCA1"],
            "notes": "supportive care",
            "rank_by": "verdict",
        }));
        let outcome = run_match(&state, &request).expect("match");
        let ids: Vec<&str> = outcome
            .response
            .likely_eligible
            .iter()
            .map(|entry| entry.nct_id.as_str())
            .collect();
        assert_eq!(ids, vec!["NCT00000902", "NCT00000901"]);
        assert_eq!(outcome.response.rank_by, "verdict");
    }

    #[test]
    fn an_incompatible_demographic_caps_the_relevance_score() {
        let docs = vec![serde_json::json!({
            "nct_id": "NCT00000903",
            "brief_title": "Breast cancer trial for women",
            "summary": "Breast cancer in women.",
            "conditions": ["Breast Cancer"],
            "sex": "FEMALE",
            "status": "RECRUITING",
            "snapshot_date": "2026-12-06",
        })];
        let rules = vec![serde_json::json!({"trial_nct": "NCT00000903", "criteria": []})];
        let (_dir, state) = crate::fixtures::state_from_docs_and_rules(&docs, &rules);
        let request = request(serde_json::json!({
            "sex": "male",
            "conditions": ["breast cancer"],
        }));
        let outcome = run_match(&state, &request).expect("match");
        let entry = outcome
            .response
            .likely_eligible
            .iter()
            .find(|entry| entry.nct_id == "NCT00000903")
            .expect("evaluated");
        assert_eq!(entry.relevance.demographic, "incompatible");
        assert!(entry.relevance.score <= 0.25, "{}", entry.relevance.score);
    }

    #[test]
    fn weights_are_overridable_by_the_caller() {
        let (_dir, state) =
            crate::fixtures::state_from_docs_and_rules(&relevance_docs(), &relevance_rules());
        let request = request(serde_json::json!({
            "nct_ids": ["NCT00000901", "NCT00000902"],
            "conditions": ["breast cancer"],
            "biomarkers": ["BRCA1"],
        }));
        let default = run_match(&state, &request).expect("match");
        assert_eq!(default.response.likely_eligible[0].nct_id, "NCT00000901");
        assert!(
            default.response.likely_eligible[0].relevance.score
                > default.response.likely_eligible[1].relevance.score
        );

        let config = RelevanceConfig {
            gene_weight: 0.0,
            ..RelevanceConfig::default()
        };
        let outcome = run_match_with_config(&state, &request, &config).expect("match");
        // With the gene weight at zero the two trials score the same, so the
        // gene-aware difference disappears.
        assert_eq!(
            outcome.response.likely_eligible[0].relevance.score,
            outcome.response.likely_eligible[1].relevance.score
        );
    }

    #[test]
    fn biomarker_profile_field_satisfies_biomarker_criterion() {
        let docs = vec![serde_json::json!({
            "nct_id": "NCT00000904",
            "brief_title": "Lung cancer trial with EGFR T790M",
            "summary": "A study in lung cancer with EGFR T790M.",
            "conditions": ["Lung Cancer"],
            "status": "RECRUITING",
            "snapshot_date": "2026-12-06",
        })];
        let rules = vec![serde_json::json!({
            "trial_nct": "NCT00000904",
            "criteria": [{
                "id": 0,
                "polarity": "inclusion",
                "kind": "biomarker",
                "slots": {
                    "conditions": [],
                    "drugs": [],
                    "biomarkers": ["EGFR T790M"],
                    "lab": null,
                    "time_window": null,
                    "negated": false,
                },
                "confidence": 1.0,
                "span": [0, 28],
                "text": "EGFR T790M mutation positive",
            }],
        })];
        let (_dir, state) = crate::fixtures::state_from_docs_and_rules(&docs, &rules);

        let with_biomarker = request(serde_json::json!({
            "conditions": ["lung cancer"],
            "biomarkers": ["EGFR (T790M)"],
        }));
        let outcome = run_match(&state, &with_biomarker).expect("match");
        let entry = outcome
            .response
            .likely_eligible
            .iter()
            .chain(&outcome.response.possibly_eligible)
            .chain(&outcome.response.likely_ineligible)
            .find(|entry| entry.nct_id == "NCT00000904")
            .expect("NCT00000904 evaluated");
        assert!(
            entry
                .explanation
                .iter()
                .any(|explained| explained.line.contains("[Biomarker] Satisfied")),
            "{:?}",
            entry.explanation
        );

        let without_biomarker = request(serde_json::json!({
            "conditions": ["lung cancer"],
        }));
        let outcome = run_match(&state, &without_biomarker).expect("match");
        let entry = outcome
            .response
            .likely_eligible
            .iter()
            .chain(&outcome.response.possibly_eligible)
            .chain(&outcome.response.likely_ineligible)
            .find(|entry| entry.nct_id == "NCT00000904")
            .expect("NCT00000904 evaluated");
        assert!(
            entry
                .explanation
                .iter()
                .any(|explained| explained.line.contains("[Biomarker] Unknown")),
            "{:?}",
            entry.explanation
        );
    }
}
