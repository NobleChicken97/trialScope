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
    Criterion, LabValue, MAY_BE_ELIGIBLE_WORDING, MatchConfig, PatientProfile, Sex, Verdict,
    evaluate_ruleset, explain,
};
use serde::{Deserialize, Serialize};

use crate::SAFETY_STATEMENT;
use crate::profile::{self, ExtractedField};
use crate::search::{self, SearchError};
use crate::state::AppState;

/// Results per group when `k` is not given.
pub const DEFAULT_MATCH_K: usize = 50;

/// Maximum results per group.
pub const MAX_MATCH_K: usize = 200;

/// Maximum accepted request body size: 8 KiB.
pub const MAX_MATCH_BODY_BYTES: usize = 8 * 1024;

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
    /// Trials to evaluate instead of searching. Defaults to every trial with
    /// rules.
    pub nct_ids: Option<Vec<String>>,
    /// Results per group, default [`DEFAULT_MATCH_K`], capped at
    /// [`MAX_MATCH_K`].
    pub k: Option<usize>,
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

/// One grouped match result.
#[derive(Serialize)]
pub struct MatchEntry {
    /// ClinicalTrials.gov identifier.
    pub nct_id: String,
    /// Brief registry title.
    pub title: String,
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
/// results). Without them the search result set is the candidate set, or -
/// when there is no search text at all - every trial with rules.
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
    if query.is_empty() {
        return Ok((state.rules.keys().cloned().collect(), HashMap::new()));
    }
    let hits = search::search(state, query, k)?;
    let scores = hits
        .iter()
        .map(|hit| (hit.nct_id.clone(), hit.score))
        .collect();
    Ok((hits.into_iter().map(|hit| hit.nct_id).collect(), scores))
}

/// Evaluates every candidate and sorts by verdict, then score descending and
/// NCT id ascending.
fn ranked(
    state: &AppState,
    profile: &PatientProfile,
    scores: &HashMap<String, f32>,
    candidates: Vec<String>,
) -> Vec<(Verdict, f32, MatchEntry)> {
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
        ranked.push((
            trial.verdict,
            scores.get(&nct_id).copied().unwrap_or(0.0),
            MatchEntry {
                nct_id,
                title: meta.brief_title.clone().unwrap_or_default(),
                verdict: verdict_key(trial.verdict),
                unknown_count: trial.unknown_count,
                violated_count: trial.violated_count,
                exclusion_suppressed: trial.suppressed_ineligible,
                explanation,
                safety: SAFETY_STATEMENT,
            },
        ));
    }
    ranked.sort_by(|left, right| {
        verdict_rank(left.0)
            .cmp(&verdict_rank(right.0))
            .then_with(|| right.1.total_cmp(&left.1))
            .then_with(|| left.2.nct_id.cmp(&right.2.nct_id))
    });
    ranked
}

/// Splits the sorted entries into the three response groups, capping each at
/// `k`.
fn group(
    ranked: Vec<(Verdict, f32, MatchEntry)>,
    k: usize,
) -> (Vec<MatchEntry>, Vec<MatchEntry>, Vec<MatchEntry>) {
    let mut likely = Vec::new();
    let mut possibly = Vec::new();
    let mut ineligible = Vec::new();
    for (verdict, _, entry) in ranked {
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
/// Returns [`SearchError`] when a segment posting list is malformed while
/// scoring the candidate search.
pub fn run_match(state: &AppState, request: &MatchRequest) -> Result<MatchOutcome, SearchError> {
    let started = Instant::now();
    let k = request.k.unwrap_or(DEFAULT_MATCH_K).min(MAX_MATCH_K);
    let extracted = profile::extract(&request.notes);
    let merged = extracted.merge(&request.profile());
    let mut outcome = MatchOutcome::empty(k);
    outcome.response.extracted = extracted.fields();
    if k > 0 {
        let query = request.query_text();
        let (candidate_ids, scores) = candidates(state, request, &query, k)?;
        let ranked = ranked(state, &merged, &scores, candidate_ids);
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
    use super::{MatchRequest, audit_line, run_match};
    use crate::fixtures::test_state;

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
        // No search text: every candidate scores 0, so each group is ordered
        // by NCT id alone.
        let request = request(serde_json::json!({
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
}
