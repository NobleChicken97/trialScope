//! Conservative criterion evaluation and trial-level matching.
//!
//! Every criterion evaluates to exactly one of three outcomes:
//!
//! - [`Evaluation::Satisfied`]: the profile positively meets the criterion;
//! - [`Evaluation::Violated`]: the profile positively contradicts it;
//! - [`Evaluation::Unknown`]: the profile does not carry enough information,
//!   or the criterion kind is not checked automatically.
//!
//! Uncertainty is deliberately biased toward [`Evaluation::Unknown`]: free-text
//! profile entries that do not match a criterion are *not* evidence of absence
//! (a synonym or an omitted condition would turn a match into a false
//! exclusion), so they stay unknown instead of violated. Unknown criteria
//! reduce confidence and are listed; they never exclude a trial.
//!
//! # Verdict logic
//!
//! For each criterion of a [`RuleSet`]:
//!
//! | criterion | evaluation | effect |
//! |---|---|---|
//! | inclusion | violated | counts against the trial |
//! | exclusion | satisfied | counts against the trial |
//! | any | unknown | increases `unknown_count` |
//! | any | otherwise | no effect |
//!
//! The verdict is then:
//!
//! | condition | verdict |
//! |---|---|
//! | at least one criterion counted against | [`Verdict::LikelyIneligible`] |
//! | no such criterion, `unknown_count <= max_unknown_for_likely` | [`Verdict::LikelyEligible`] |
//! | no such criterion, more unknowns | [`Verdict::PossiblyEligible`] |
//!
//! One conservative guard sits on top of the table: a *negated* exclusion whose
//! written statement is satisfied is downgraded to unknown instead of
//! disqualifying, because the written statement and the disqualifying
//! predicate point in opposite directions there.
//!
//! The crate never states eligibility as a fact. The only affirmative
//! user-facing sentence is [`MAY_BE_ELIGIBLE_WORDING`].

use crate::criterion::{Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet};
use crate::explanation::CriterionEvaluation;
use crate::profile::{PatientProfile, Sex};

/// Outcome of evaluating one criterion against a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Evaluation {
    /// The profile positively meets the criterion.
    Satisfied,
    /// The profile positively contradicts the criterion.
    Violated,
    /// The profile does not carry enough information, or the kind is not
    /// checked automatically.
    Unknown,
}

/// One criterion evaluation with the evidence behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct CriterionResult {
    /// The three-valued outcome.
    pub result: Evaluation,
    /// Human-readable justification.
    pub reason: String,
    /// Profile field that was used, when one was.
    pub profile_field: Option<String>,
}

impl CriterionResult {
    fn satisfied(reason: impl Into<String>, field: Option<&str>) -> Self {
        Self {
            result: Evaluation::Satisfied,
            reason: reason.into(),
            profile_field: field.map(str::to_owned),
        }
    }

    fn violated(reason: impl Into<String>, field: Option<&str>) -> Self {
        Self {
            result: Evaluation::Violated,
            reason: reason.into(),
            profile_field: field.map(str::to_owned),
        }
    }

    fn unknown(reason: impl Into<String>, field: Option<&str>) -> Self {
        Self {
            result: Evaluation::Unknown,
            reason: reason.into(),
            profile_field: field.map(str::to_owned),
        }
    }
}

/// Thresholds that turn per-criterion evaluations into a trial verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchConfig {
    /// Maximum number of unknown criteria that still allows a
    /// [`Verdict::LikelyEligible`] verdict; more unknowns downgrade to
    /// [`Verdict::PossiblyEligible`].
    pub max_unknown_for_likely: usize,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            max_unknown_for_likely: 2,
        }
    }
}

/// Trial-level eligibility verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// No criterion counted against the trial and few are unknown.
    LikelyEligible,
    /// No criterion counted against the trial but many are unknown.
    PossiblyEligible,
    /// At least one criterion counted against the trial.
    LikelyIneligible,
}

impl Verdict {
    /// Lowercase label used in explanations.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LikelyEligible => "likely eligible",
            Self::PossiblyEligible => "possibly eligible",
            Self::LikelyIneligible => "likely ineligible",
        }
    }
}

/// Result of matching one rule set against one profile.
#[derive(Debug, Clone, PartialEq)]
pub struct TrialMatch {
    /// Overall verdict.
    pub verdict: Verdict,
    /// One evaluation per criterion, in input order.
    pub reasons: Vec<CriterionEvaluation>,
    /// Number of criteria that evaluated to unknown.
    pub unknown_count: usize,
    /// Number of criteria that counted against the trial: violated inclusions
    /// plus satisfied (non-negated) exclusions.
    pub violated_count: usize,
}

/// The only affirmative eligibility sentence this crate may produce.
///
/// User-facing output must never state eligibility as a fact
/// (`docs/safety.md` section 2). Use this constant, or
/// [`may_be_eligible_wording`], instead of writing the sentence by hand.
pub const MAY_BE_ELIGIBLE_WORDING: &str = "may be eligible based on the information provided";

/// Returns the only affirmative eligibility sentence this crate may produce.
#[must_use]
pub const fn may_be_eligible_wording() -> &'static str {
    MAY_BE_ELIGIBLE_WORDING
}

/// Evaluates one criterion against a profile.
///
/// Supported kinds are age, sex, condition, medication, lab value,
/// performance status (ECOG upper bounds only) and pregnancy. Every other kind
/// returns [`Evaluation::Unknown`] with a reason saying it is not checked
/// automatically. Slots are matched case-insensitively: a criterion phrase
/// matches a profile entry when all of its word tokens appear in the entry
/// (so `diabetes` matches `type 2 diabetes`, while `breast cancer` does not
/// match a bare `cancer` entry).
///
/// # Examples
///
/// ```
/// use browspriv_eligibility::{
///     Criterion, CriterionKind, Evaluation, PatientProfile, Polarity, evaluate_criterion,
/// };
///
/// let criterion =
///     Criterion::new(1, Polarity::Inclusion, CriterionKind::Age, "18 years or older");
/// let profile = PatientProfile {
///     age_days: Some(30 * 365),
///     ..PatientProfile::default()
/// };
/// assert_eq!(evaluate_criterion(&criterion, &profile).result, Evaluation::Satisfied);
///
/// // An empty profile is unknown, never violated.
/// assert_eq!(
///     evaluate_criterion(&criterion, &PatientProfile::default()).result,
///     Evaluation::Unknown
/// );
/// ```
#[must_use]
pub fn evaluate_criterion(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let base = match criterion.kind {
        CriterionKind::Age => evaluate_age(criterion, profile),
        CriterionKind::Sex => evaluate_sex(criterion, profile),
        CriterionKind::Condition => evaluate_terms(
            &criterion.slots.conditions,
            &profile.conditions,
            "conditions",
        ),
        CriterionKind::Medication => {
            evaluate_terms(&criterion.slots.drugs, &profile.medications, "medications")
        }
        CriterionKind::LabValue => evaluate_lab_value(criterion, profile),
        CriterionKind::PerformanceStatus => evaluate_performance_status(criterion, profile),
        CriterionKind::Pregnancy => evaluate_pregnancy(criterion, profile),
        CriterionKind::Stage
        | CriterionKind::PriorTreatment
        | CriterionKind::Comorbidity
        | CriterionKind::Procedure
        | CriterionKind::Lifestyle
        | CriterionKind::Consent
        | CriterionKind::Other => CriterionResult::unknown(
            format!(
                "{:?} criteria are not checked automatically",
                criterion.kind
            ),
            None,
        ),
    };
    apply_negation(base, criterion.slots.negated)
}

/// Matches a whole rule set against a profile.
///
/// See the module documentation for the verdict table. Reordering criteria
/// never changes the verdict or the counts, and unknown criteria alone never
/// produce [`Verdict::LikelyIneligible`].
///
/// # Examples
///
/// ```
/// use browspriv_eligibility::{
///     Criterion, CriterionKind, MatchConfig, PatientProfile, Polarity, RuleSet,
///     evaluate_ruleset,
/// };
///
/// let mut criterion =
///     Criterion::new(1, Polarity::Inclusion, CriterionKind::Condition, "Diagnosis of diabetes");
/// criterion.slots.conditions = vec!["diabetes".to_string()];
/// let mut rules = RuleSet::new("NCT00000001");
/// rules.criteria.push(criterion);
///
/// let profile = PatientProfile {
///     conditions: vec!["type 2 diabetes".to_string()],
///     ..PatientProfile::default()
/// };
/// let outcome = evaluate_ruleset(&rules, &profile, &MatchConfig::default());
/// assert_eq!(outcome.verdict.label(), "likely eligible");
/// assert_eq!(outcome.unknown_count, 0);
///
/// // With no profile information at all the trial is not excluded.
/// let empty = evaluate_ruleset(&rules, &PatientProfile::default(), &MatchConfig::default());
/// assert_eq!(empty.violated_count, 0);
/// ```
#[must_use]
pub fn evaluate_ruleset(
    rules: &RuleSet,
    profile: &PatientProfile,
    config: &MatchConfig,
) -> TrialMatch {
    let mut reasons = Vec::with_capacity(rules.criteria.len());
    let mut unknown_count = 0;
    let mut violated_count = 0;
    let mut excluding = false;

    for criterion in &rules.criteria {
        let evaluated = evaluate_criterion(criterion, profile);
        let (result, reason) =
            conservative_exclusion(criterion, evaluated.result, evaluated.reason);
        match (criterion.polarity, result) {
            (Polarity::Inclusion, Evaluation::Violated)
            | (Polarity::Exclusion, Evaluation::Satisfied) => {
                excluding = true;
                violated_count += 1;
            }
            (_, Evaluation::Unknown) => unknown_count += 1,
            _ => {}
        }
        reasons.push(CriterionEvaluation {
            criterion_id: criterion.id,
            kind: criterion.kind,
            result,
            confidence: criterion.confidence,
            reason,
            profile_field: evaluated.profile_field,
        });
    }

    let verdict = if excluding {
        Verdict::LikelyIneligible
    } else if unknown_count <= config.max_unknown_for_likely {
        Verdict::LikelyEligible
    } else {
        Verdict::PossiblyEligible
    };

    TrialMatch {
        verdict,
        reasons,
        unknown_count,
        violated_count,
    }
}

/// A satisfied negated exclusion is never allowed to disqualify: the written
/// statement being true and the disqualifying predicate being true point in
/// opposite directions, so the honest answer is unknown.
fn conservative_exclusion(
    criterion: &Criterion,
    result: Evaluation,
    reason: String,
) -> (Evaluation, String) {
    if criterion.polarity == Polarity::Exclusion
        && criterion.slots.negated
        && result == Evaluation::Satisfied
    {
        (
            Evaluation::Unknown,
            format!("conservative: a satisfied negated exclusion never disqualifies ({reason})"),
        )
    } else {
        (result, reason)
    }
}

fn apply_negation(result: CriterionResult, negated: bool) -> CriterionResult {
    if !negated {
        return result;
    }
    let original = result.result;
    let flipped = match original {
        Evaluation::Satisfied => Evaluation::Violated,
        Evaluation::Violated => Evaluation::Satisfied,
        Evaluation::Unknown => Evaluation::Unknown,
    };
    let reason = result.reason;
    let prefix = if flipped == Evaluation::Unknown {
        "negated criterion, still unknown".to_string()
    } else {
        format!("negated criterion (underlying check {original:?})")
    };
    CriterionResult {
        result: flipped,
        reason: format!("{prefix}: {reason}"),
        profile_field: result.profile_field,
    }
}

/// Splits text into lowercase word tokens, dropping punctuation, so that
/// `Type 2 Diabetes` and `type 2 diabetes` compare equal.
fn word_tokens(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// True when every token of `needle` appears in `haystack`.
fn tokens_cover(needle: &[String], haystack: &[String]) -> bool {
    !needle.is_empty() && needle.iter().all(|token| haystack.contains(token))
}

/// True when the two token lists share at least one token.
fn shares_token(left: &[String], right: &[String]) -> bool {
    left.iter().any(|token| right.contains(token))
}

/// Matches criterion terms against a profile list.
///
/// A full match requires the criterion tokens to be covered by one profile
/// entry. Partial overlap, an empty profile list and no overlap all stay
/// unknown: a free-text profile entry can never prove absence.
fn evaluate_terms(terms: &[String], profile_terms: &[String], field: &str) -> CriterionResult {
    if terms.is_empty() {
        return CriterionResult::unknown(
            "the criterion has no condition or drug slots to match",
            None,
        );
    }
    let mut partial = false;
    for term in terms {
        let needle = word_tokens(term);
        for candidate in profile_terms {
            let haystack = word_tokens(candidate);
            if tokens_cover(&needle, &haystack) {
                return CriterionResult::satisfied(
                    format!("matched profile {field} entry \"{candidate}\""),
                    Some(field),
                );
            }
            if shares_token(&needle, &haystack) {
                partial = true;
            }
        }
    }
    if partial {
        CriterionResult::unknown(
            format!("only a partial token match in the profile {field}; not confirmed"),
            Some(field),
        )
    } else if profile_terms.is_empty() {
        CriterionResult::unknown(
            format!("the profile does not provide any {field}"),
            Some(field),
        )
    } else {
        CriterionResult::unknown(
            format!("no profile {field} entry matches the criterion"),
            Some(field),
        )
    }
}

fn approx_eq(left: f64, right: f64) -> bool {
    let scale = left.abs().max(right.abs()).max(1.0);
    (left - right).abs() <= 1e-9 * scale
}

/// Evaluates a lab-value criterion against the profile.
///
/// A criterion may carry several lab checks ([`crate::criterion::Slots::labs`]).
/// Every check must be satisfied (AND): one violated check violates the
/// criterion, otherwise one unknown check makes it unknown, and only
/// all-satisfied is satisfied. A single check keeps the plain per-check reason.
fn evaluate_lab_value(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let checks = criterion.slots.lab_checks();
    if checks.is_empty() {
        return CriterionResult::unknown("the criterion has no structured lab check", Some("labs"));
    }
    if let [check] = checks {
        return evaluate_lab_check(check, profile);
    }
    let mut unknown: Option<CriterionResult> = None;
    for check in checks {
        let result = evaluate_lab_check(check, profile);
        match result.result {
            Evaluation::Satisfied => {}
            Evaluation::Violated => return result,
            Evaluation::Unknown => {
                if unknown.is_none() {
                    unknown = Some(result);
                }
            }
        }
    }
    unknown.unwrap_or_else(|| {
        CriterionResult::satisfied(
            format!("all {} lab checks are satisfied", checks.len()),
            Some("labs"),
        )
    })
}

/// Evaluates one laboratory check against the profile's lab values.
fn evaluate_lab_check(check: &LabCheck, profile: &PatientProfile) -> CriterionResult {
    if !check.threshold.is_finite() {
        return CriterionResult::unknown("the lab threshold is not a finite number", Some("labs"));
    }
    let name = &check.name;
    let name_tokens = word_tokens(name);
    if name_tokens.is_empty() {
        return CriterionResult::unknown("the lab check has no name", Some("labs"));
    }
    let Some(lab) = profile
        .labs
        .iter()
        .find(|lab| tokens_cover(&name_tokens, &word_tokens(&lab.name)))
    else {
        return CriterionResult::unknown(
            format!("the profile does not provide a lab value named \"{name}\""),
            Some("labs"),
        );
    };
    if !lab.unit.trim().eq_ignore_ascii_case(check.unit.trim()) {
        let profile_unit = &lab.unit;
        let criterion_unit = &check.unit;
        return CriterionResult::unknown(
            format!(
                "unit mismatch: criterion uses \"{criterion_unit}\", profile uses \"{profile_unit}\""
            ),
            Some("labs"),
        );
    }
    if lab.value.is_nan() {
        return CriterionResult::unknown("the profile lab value is not a number", Some("labs"));
    }
    let threshold = check.threshold;
    let holds = match check.comparator {
        LabComparator::Lt => lab.value < threshold,
        LabComparator::Le => lab.value <= threshold,
        LabComparator::Gt => lab.value > threshold,
        LabComparator::Ge => lab.value >= threshold,
        LabComparator::Eq => approx_eq(lab.value, threshold),
    };
    let symbol = check.comparator.symbol();
    let value = lab.value;
    let unit = &lab.unit;
    if holds {
        CriterionResult::satisfied(
            format!("{value} {unit} satisfies {symbol} {threshold} {unit}"),
            Some("labs"),
        )
    } else {
        CriterionResult::violated(
            format!("{value} {unit} does not satisfy {symbol} {threshold} {unit}"),
            Some("labs"),
        )
    }
}

const FEMALE_WORDS: &[&str] = &[
    "female",
    "females",
    "woman",
    "women",
    "girl",
    "girls",
    "postmenopausal",
    "lactating",
    "breastfeeding",
];

const MALE_WORDS: &[&str] = &["male", "males", "man", "men", "boy", "boys"];

fn evaluate_sex(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let tokens = word_tokens(&criterion.text);
    let mentions_female = tokens
        .iter()
        .any(|token| FEMALE_WORDS.contains(&token.as_str()));
    let mentions_male = tokens
        .iter()
        .any(|token| MALE_WORDS.contains(&token.as_str()));
    match (mentions_female, mentions_male) {
        (true, true) => CriterionResult::satisfied(
            "the criterion mentions both sexes; no sex restriction",
            Some("sex"),
        ),
        (false, false) => CriterionResult::unknown(
            "could not determine the required sex from the criterion text",
            Some("sex"),
        ),
        (true, false) => sex_match(Sex::Female, profile.sex),
        (false, true) => sex_match(Sex::Male, profile.sex),
    }
}

fn sex_match(required: Sex, actual: Option<Sex>) -> CriterionResult {
    match actual {
        None => CriterionResult::unknown("the profile does not provide a sex", Some("sex")),
        Some(value) if value == required => CriterionResult::satisfied(
            format!("the profile sex ({value:?}) matches the criterion ({required:?})"),
            Some("sex"),
        ),
        Some(Sex::Other) => CriterionResult::unknown(
            "the profile sex cannot be matched against a sex-specific criterion",
            Some("sex"),
        ),
        Some(value) => CriterionResult::violated(
            format!("the criterion requires {required:?} and the profile is {value:?}"),
            Some("sex"),
        ),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct AgeBounds {
    min: Option<u32>,
    max: Option<u32>,
}

impl AgeBounds {
    fn describe(self) -> String {
        match (self.min, self.max) {
            (Some(min), Some(max)) => format!("{min} to {max} years"),
            (Some(min), None) => format!("at least {min} years"),
            (None, Some(max)) => format!("at most {max} years"),
            (None, None) => "no age bound".to_string(),
        }
    }
}

/// Tokenizes while keeping comparison symbols as their own tokens, so
/// `>=18` becomes `[">", "=", "18"]` and `18-75` becomes `["18", "75"]`.
fn lex(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            current.extend(character.to_lowercase());
        } else {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            if matches!(character, '<' | '>' | '=' | '≤' | '≥') {
                tokens.push(character.to_string());
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn contains_pair(tokens: &[String], first: &str, second: &str) -> bool {
    tokens
        .windows(2)
        .any(|pair| pair[0] == first && pair[1] == second)
}

fn is_age_number(tokens: &[String], index: usize) -> bool {
    let after = &tokens[index + 1..tokens.len().min(index + 5)];
    if after
        .iter()
        .any(|token| matches!(token.as_str(), "year" | "years" | "yr" | "yrs" | "yo"))
    {
        return true;
    }
    let start = index.saturating_sub(4);
    for token in tokens[start..index].iter().rev() {
        if token == "age" || token == "aged" {
            return true;
        }
        if token.parse::<u32>().is_ok() {
            return false;
        }
    }
    false
}

fn single_age_bound(tokens: &[String], index: usize, value: u32) -> AgeBounds {
    let before = &tokens[index.saturating_sub(4)..index];
    let after = &tokens[index + 1..tokens.len().min(index + 4)];
    let says_max = before.iter().any(|token| {
        matches!(
            token.as_str(),
            "under" | "below" | "younger" | "less" | "max" | "maximum" | "≤" | "<"
        )
    }) || after
        .iter()
        .any(|token| matches!(token.as_str(), "younger" | "less" | "under"))
        || contains_pair(before, "no", "older")
        || contains_pair(before, "up", "to");
    if says_max {
        AgeBounds {
            min: None,
            max: Some(value),
        }
    } else {
        AgeBounds {
            min: Some(value),
            max: None,
        }
    }
}

/// Extracts an age range from criterion text.
///
/// Only numbers close to a year unit or to the word `age` are considered.
/// Two such numbers are read as an inclusive range; one number becomes a
/// minimum unless the surrounding words say otherwise (`under`, `up to`,
/// `younger than`, `no older than`, ...). Bounds are always inclusive, which
/// widens strict comparators and therefore errs toward not excluding.
fn parse_age_bounds(text: &str) -> AgeBounds {
    let tokens = lex(text);
    let numbers: Vec<(usize, u32)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            let value = token.parse::<u32>().ok()?;
            (value <= 120 && is_age_number(&tokens, index)).then_some((index, value))
        })
        .collect();
    match numbers.as_slice() {
        [] => AgeBounds::default(),
        [(index, value)] => single_age_bound(&tokens, *index, *value),
        [(first_index, first), (second_index, second), ..] => {
            if second_index - first_index > 6 {
                AgeBounds::default()
            } else {
                let (min, max) = if first <= second {
                    (*first, *second)
                } else {
                    (*second, *first)
                };
                AgeBounds {
                    min: Some(min),
                    max: Some(max),
                }
            }
        }
    }
}

fn evaluate_age(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let Some(age_days) = profile.age_days else {
        return CriterionResult::unknown("the profile does not provide an age", Some("age_days"));
    };
    let bounds = parse_age_bounds(&criterion.text);
    if bounds == AgeBounds::default() {
        return CriterionResult::unknown(
            "could not extract an age range from the criterion text",
            Some("age_days"),
        );
    }
    let age_years = age_days / 365;
    if let Some(minimum) = bounds.min.filter(|minimum| age_years < *minimum) {
        return CriterionResult::violated(
            format!("age {age_years} years is below the minimum of {minimum} years"),
            Some("age_days"),
        );
    }
    if let Some(maximum) = bounds.max.filter(|maximum| age_years > *maximum) {
        return CriterionResult::violated(
            format!("age {age_years} years is above the maximum of {maximum} years"),
            Some("age_days"),
        );
    }
    CriterionResult::satisfied(
        format!("age {age_years} years is within {}", bounds.describe()),
        Some("age_days"),
    )
}

fn evaluate_pregnancy(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let tokens = word_tokens(&criterion.text);
    if !tokens.iter().any(|token| token.starts_with("pregnan")) {
        return CriterionResult::unknown(
            "pregnancy status could not be extracted from the criterion",
            Some("pregnant"),
        );
    }
    let expects_pregnant = !tokens.iter().any(|token| {
        matches!(
            token.as_str(),
            "not" | "non" | "no" | "negative" | "without"
        )
    });
    match profile.pregnant {
        None => CriterionResult::unknown(
            "the profile does not provide pregnancy status",
            Some("pregnant"),
        ),
        Some(pregnant) if pregnant == expects_pregnant => CriterionResult::satisfied(
            format!("the profile pregnancy status ({pregnant}) matches the criterion"),
            Some("pregnant"),
        ),
        Some(pregnant) => CriterionResult::violated(
            format!(
                "the criterion expects pregnant = {expects_pregnant} and the profile is {pregnant}"
            ),
            Some("pregnant"),
        ),
    }
}

fn parse_ecog_max(tokens: &[String]) -> Option<u8> {
    let start = tokens.iter().position(|token| token == "ecog")?;
    let window = &tokens[start + 1..tokens.len().min(start + 9)];
    if window
        .iter()
        .any(|token| matches!(token.as_str(), "karnofsky" | "kps"))
    {
        return None;
    }
    let lower_bound = window.iter().any(|token| token == "≥" || token == ">")
        || contains_pair(window, "at", "least");
    if lower_bound {
        return None;
    }
    let numbers: Vec<u8> = window
        .iter()
        .filter_map(|token| token.parse::<u8>().ok())
        .filter(|number| *number <= 5)
        .collect();
    match numbers.as_slice() {
        [] => None,
        [only] => Some(*only),
        [first, second, ..] => Some((*first).max(*second)),
    }
}

fn evaluate_performance_status(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let tokens = lex(&criterion.text);
    let Some(maximum) = parse_ecog_max(&tokens) else {
        return CriterionResult::unknown(
            "could not extract an ECOG upper bound from the criterion text",
            Some("performance_status"),
        );
    };
    let Some(status) = profile.performance_status else {
        return CriterionResult::unknown(
            "the profile does not provide a performance status",
            Some("performance_status"),
        );
    };
    if status <= maximum {
        CriterionResult::satisfied(
            format!("ECOG {status} is within the maximum of {maximum}"),
            Some("performance_status"),
        )
    } else {
        CriterionResult::violated(
            format!("ECOG {status} is above the maximum of {maximum}"),
            Some("performance_status"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AgeBounds, Evaluation, MatchConfig, Verdict, evaluate_criterion, evaluate_ruleset,
        parse_age_bounds,
    };
    use crate::criterion::{Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet};
    use crate::profile::{LabValue, PatientProfile, Sex};

    fn criterion(kind: CriterionKind, text: &str) -> Criterion {
        Criterion::new(1, Polarity::Inclusion, kind, text)
    }

    fn profile() -> PatientProfile {
        PatientProfile {
            age_days: Some(30 * 365),
            sex: Some(Sex::Female),
            conditions: vec!["Type 2 Diabetes".to_string()],
            medications: vec!["Metformin 500 mg".to_string()],
            labs: vec![LabValue {
                name: "creatinine".to_string(),
                value: 1.2,
                unit: "mg/dL".to_string(),
            }],
            performance_status: Some(1),
            pregnant: Some(false),
            notes: String::new(),
        }
    }

    fn lab_check(unit: &str, threshold: f64) -> LabCheck {
        LabCheck {
            name: "creatinine".to_string(),
            comparator: LabComparator::Lt,
            threshold,
            unit: unit.to_string(),
        }
    }

    #[test]
    fn age_kind_checks_the_age_range() {
        let rule = criterion(CriterionKind::Age, "Age 18 to 75 years");
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        let young = PatientProfile {
            age_days: Some(10 * 365),
            ..profile()
        };
        let result = evaluate_criterion(&rule, &young);
        assert_eq!(result.result, Evaluation::Violated);
        assert!(result.reason.contains("below the minimum"));

        let old = PatientProfile {
            age_days: Some(80 * 365),
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&criterion(CriterionKind::Age, "under 75 years"), &old).result,
            Evaluation::Violated
        );

        let unknown = PatientProfile {
            age_days: None,
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(
                &criterion(CriterionKind::Age, "18 years or older"),
                &unknown
            )
            .result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn age_bounds_are_parsed_conservatively() {
        assert_eq!(
            parse_age_bounds("18 years or older"),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
        assert_eq!(
            parse_age_bounds("between 18 and 75 years"),
            AgeBounds {
                min: Some(18),
                max: Some(75)
            }
        );
        assert_eq!(
            parse_age_bounds("18-75 years"),
            AgeBounds {
                min: Some(18),
                max: Some(75)
            }
        );
        assert_eq!(
            parse_age_bounds("under 18 years"),
            AgeBounds {
                min: None,
                max: Some(18)
            }
        );
        assert_eq!(
            parse_age_bounds("Age \u{2265} 18"),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
        assert_eq!(
            parse_age_bounds("ECOG 0-1, no age limit"),
            AgeBounds::default()
        );
    }

    #[test]
    fn sex_kind_checks_the_profile_sex() {
        let rule = criterion(CriterionKind::Sex, "Female participants only");
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        let male = PatientProfile {
            sex: Some(Sex::Male),
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &male).result,
            Evaluation::Violated
        );

        let unknown = PatientProfile {
            sex: None,
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &unknown).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn condition_kind_matches_case_insensitively() {
        let mut rule = criterion(CriterionKind::Condition, "Diagnosis of diabetes");
        rule.slots.conditions = vec!["diabetes".to_string()];
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        rule.slots.conditions = vec!["asthma".to_string()];
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn medication_kind_matches_the_medication_list() {
        let mut rule = criterion(CriterionKind::Medication, "Current metformin");
        rule.slots.drugs = vec!["METFORMIN".to_string()];
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        rule.slots.drugs = vec!["insulin".to_string()];
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn lab_kind_requires_the_same_unit() {
        let mut rule = criterion(CriterionKind::LabValue, "creatinine below 1.5 mg/dL");
        rule.slots.lab = Some(lab_check("mg/dL", 1.5));
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        rule.slots.lab = Some(lab_check("mg/dL", 1.0));
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Violated
        );

        rule.slots.lab = Some(lab_check("umol/L", 1.5));
        let result = evaluate_criterion(&rule, &profile());
        assert_eq!(result.result, Evaluation::Unknown);
        assert!(result.reason.contains("unit mismatch"));

        rule.slots.lab = None;
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn multi_lab_requires_every_check() {
        let mut rule = criterion(CriterionKind::LabValue, "creatinine and platelets");
        rule.slots.labs = vec![
            lab_check("mg/dL", 1.5),
            LabCheck {
                name: "platelets".to_string(),
                comparator: LabComparator::Ge,
                threshold: 100.0,
                unit: "K/uL".to_string(),
            },
        ];
        let multi = PatientProfile {
            labs: vec![
                LabValue {
                    name: "creatinine".to_string(),
                    value: 1.2,
                    unit: "mg/dL".to_string(),
                },
                LabValue {
                    name: "platelets".to_string(),
                    value: 150.0,
                    unit: "K/uL".to_string(),
                },
            ],
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &multi).result,
            Evaluation::Satisfied
        );

        // One violated check violates the criterion even when the other holds.
        let mut violated = rule.clone();
        violated.slots.labs[1].threshold = 200.0;
        assert_eq!(
            evaluate_criterion(&violated, &multi).result,
            Evaluation::Violated
        );

        // One unknown check, no violation: the criterion is unknown.
        let mut unknown = rule.clone();
        unknown.slots.labs[1].name = "hemoglobin".to_string();
        assert_eq!(
            evaluate_criterion(&unknown, &multi).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn performance_status_kind_reads_ecog_bounds() {
        let rule = criterion(
            CriterionKind::PerformanceStatus,
            "ECOG performance status 0-1",
        );
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Satisfied
        );

        let worse = PatientProfile {
            performance_status: Some(3),
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &worse).result,
            Evaluation::Violated
        );

        let karnofsky = criterion(
            CriterionKind::PerformanceStatus,
            "Karnofsky performance status at least 70",
        );
        assert_eq!(
            evaluate_criterion(&karnofsky, &profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn pregnancy_kind_checks_the_pregnancy_field() {
        let rule = criterion(CriterionKind::Pregnancy, "Pregnant or breastfeeding");
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Violated
        );

        let pregnant = PatientProfile {
            pregnant: Some(true),
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &pregnant).result,
            Evaluation::Satisfied
        );

        let unknown = PatientProfile {
            pregnant: None,
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &unknown).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn unsupported_kinds_are_unknown() {
        let kinds = [
            CriterionKind::Stage,
            CriterionKind::PriorTreatment,
            CriterionKind::Comorbidity,
            CriterionKind::Procedure,
            CriterionKind::Lifestyle,
            CriterionKind::Consent,
            CriterionKind::Other,
        ];
        for kind in kinds {
            let result = evaluate_criterion(&criterion(kind, "some criterion text"), &profile());
            assert_eq!(result.result, Evaluation::Unknown, "{kind:?}");
            assert!(
                result.reason.contains("not checked automatically"),
                "{kind:?}"
            );
            assert_eq!(result.profile_field, None, "{kind:?}");
        }
    }

    #[test]
    fn negation_flips_satisfied_and_violated() {
        let mut rule = criterion(CriterionKind::Condition, "No history of asthma");
        rule.slots.conditions = vec!["asthma".to_string()];
        rule.slots.negated = true;

        // No asthma entry: the underlying check is unknown, so the negation
        // cannot confirm anything either.
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Unknown
        );

        let asthmatic = PatientProfile {
            conditions: vec!["asthma".to_string()],
            ..profile()
        };
        let result = evaluate_criterion(&rule, &asthmatic);
        assert_eq!(result.result, Evaluation::Violated);
        assert!(result.reason.contains("negated"));
    }

    #[test]
    fn exclusion_satisfied_makes_the_trial_likely_ineligible() {
        let mut rule = criterion(CriterionKind::Condition, "History of asthma");
        rule.id = 7;
        rule.polarity = Polarity::Exclusion;
        rule.slots.conditions = vec!["asthma".to_string()];
        let rules = RuleSet {
            trial_nct: "NCT00000001".to_string(),
            criteria: vec![rule],
        };
        let asthmatic = PatientProfile {
            conditions: vec!["asthma".to_string()],
            ..profile()
        };
        let outcome = evaluate_ruleset(&rules, &asthmatic, &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::LikelyIneligible);
        assert_eq!(outcome.violated_count, 1);
    }

    #[test]
    fn unknown_count_controls_the_verdict() {
        let criteria: Vec<Criterion> = (0..3)
            .map(|id| {
                let mut rule = criterion(CriterionKind::Stage, "Stage II or higher");
                rule.id = id;
                rule
            })
            .collect();
        let rules = RuleSet {
            trial_nct: "NCT00000002".to_string(),
            criteria,
        };

        let strict = MatchConfig {
            max_unknown_for_likely: 2,
        };
        let outcome = evaluate_ruleset(&rules, &profile(), &strict);
        assert_eq!(outcome.verdict, Verdict::PossiblyEligible);
        assert_eq!(outcome.unknown_count, 3);
        assert_eq!(outcome.violated_count, 0);

        let relaxed = MatchConfig {
            max_unknown_for_likely: 3,
        };
        assert_eq!(
            evaluate_ruleset(&rules, &profile(), &relaxed).verdict,
            Verdict::LikelyEligible
        );
    }

    #[test]
    fn empty_ruleset_is_likely_eligible_by_the_count_rule() {
        let rules = RuleSet::new("NCT00000003");
        let outcome = evaluate_ruleset(&rules, &profile(), &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::LikelyEligible);
        assert_eq!(outcome.unknown_count, 0);
        assert_eq!(outcome.violated_count, 0);
        assert_eq!(outcome.reasons, []);
    }

    #[test]
    fn satisfied_negated_exclusion_never_excludes() {
        let mut rule = criterion(CriterionKind::Sex, "No males");
        rule.polarity = Polarity::Exclusion;
        rule.slots.negated = true;
        let rules = RuleSet {
            trial_nct: "NCT00000004".to_string(),
            criteria: vec![rule],
        };
        // The profile is female: the underlying sex check is violated, so the
        // negated criterion is satisfied, but it must not disqualify.
        let outcome = evaluate_ruleset(&rules, &profile(), &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::LikelyEligible);
        assert_eq!(outcome.unknown_count, 1);
        assert_eq!(outcome.violated_count, 0);
    }

    #[test]
    fn verdict_labels_follow_the_prd_vocabulary() {
        assert_eq!(Verdict::LikelyEligible.label(), "likely eligible");
        assert_eq!(Verdict::PossiblyEligible.label(), "possibly eligible");
        assert_eq!(Verdict::LikelyIneligible.label(), "likely ineligible");
    }
}
