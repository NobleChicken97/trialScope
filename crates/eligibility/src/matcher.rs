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
//! | at least one counting violation, at least one from a confident age/sex/pregnancy/lab criterion | [`Verdict::LikelyIneligible`] |
//! | at least one counting violation, none from such a criterion, safety gate on | [`Verdict::PossiblyEligible`] (`suppressed_ineligible`) |
//! | no counting violation, `unknown_count <= max_unknown_for_likely` | [`Verdict::LikelyEligible`] |
//! | no counting violation, more unknowns | [`Verdict::PossiblyEligible`] |
//!
//! Two conservative guards sit on top of the table. A *negated* exclusion
//! whose written statement is satisfied is downgraded to unknown instead of
//! disqualifying, because the written statement and the disqualifying
//! predicate point in opposite directions there. An *age* exclusion with only
//! a minimum ("at least 18 years") is an inclusion requirement written in the
//! exclusion section and also does not disqualify.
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

/// Default confidence at or above which a counting violation may make a trial
/// [`Verdict::LikelyIneligible`] when the product safety gate is on.
pub const DEFAULT_EXCLUSION_CONFIDENCE: f32 = 0.8;

/// Thresholds that turn per-criterion evaluations into a trial verdict.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchConfig {
    /// Maximum number of unknown criteria that still allows a
    /// [`Verdict::LikelyEligible`] verdict; more unknowns downgrade to
    /// [`Verdict::PossiblyEligible`].
    pub max_unknown_for_likely: usize,
    /// Product safety gate: only count an exclusion toward
    /// [`Verdict::LikelyIneligible`] when at least one violation comes from a
    /// criterion of a decidable kind (age, sex, pregnancy or lab value) with
    /// confidence at or above [`Self::exclusion_confidence_threshold`].
    ///
    /// When no such violation exists, a trial with counting violations is
    /// downgraded to [`Verdict::PossiblyEligible`] and the downgrade is
    /// recorded on [`TrialMatch::suppressed_ineligible`]. This buys down false
    /// exclusions at the cost of exclusion coverage.
    pub suppress_ineligible_unless_confident: bool,
    /// Confidence floor for the safety gate.
    pub exclusion_confidence_threshold: f32,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            max_unknown_for_likely: 2,
            suppress_ineligible_unless_confident: true,
            exclusion_confidence_threshold: DEFAULT_EXCLUSION_CONFIDENCE,
        }
    }
}

/// Trial-level eligibility verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// No criterion counted against the trial and few are unknown.
    LikelyEligible,
    /// No counting violation but many unknowns, or a counting violation the
    /// safety gate refused to turn into [`Verdict::LikelyIneligible`].
    PossiblyEligible,
    /// At least one confident age, sex, pregnancy or lab-value criterion
    /// counted against the trial.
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
    /// True when counting violations existed but the product safety gate
    /// withheld [`Verdict::LikelyIneligible`] because no violation came from a
    /// confident age, sex, pregnancy or lab-value criterion. The verdict is
    /// then [`Verdict::PossiblyEligible`].
    pub suppressed_ineligible: bool,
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
        CriterionKind::Condition => evaluate_conditions(criterion, profile),
        CriterionKind::Medication => evaluate_terms(
            &criterion.slots.drugs,
            &profile.medications,
            "medications",
            false,
        ),
        CriterionKind::LabValue => evaluate_lab_value(criterion, profile),
        CriterionKind::Biomarker => evaluate_biomarker(criterion, profile),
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
    // An age statement is a numeric bound whose direction is written in the
    // text ("under 18", "18 or older"). A criterion-wide negation usually
    // belongs to another concept in the same segment ("non-pregnant women
    // >= 18 years"), so flipping the age result would invert a correct bound.
    // Pregnancy text is also parsed directly, including its own negation
    // ("must not be pregnant", "negative pregnancy test"); applying the
    // generic slot negation on top would double-negate and turn those into
    // "must be pregnant".
    let negated = criterion.slots.negated
        && !matches!(
            criterion.kind,
            CriterionKind::Age | CriterionKind::Pregnancy
        );
    apply_negation(base, negated)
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
    let mut counting_against = false;
    let mut confident_exclusion = false;

    for criterion in &rules.criteria {
        let evaluated = evaluate_criterion(criterion, profile);
        let (result, reason) =
            conservative_exclusion(criterion, evaluated.result, evaluated.reason);
        match (criterion.polarity, result) {
            (Polarity::Inclusion, Evaluation::Violated)
            | (Polarity::Exclusion, Evaluation::Satisfied) => {
                counting_against = true;
                violated_count += 1;
                if kind_can_exclude_confidently(criterion.kind)
                    && criterion.confidence >= config.exclusion_confidence_threshold
                {
                    confident_exclusion = true;
                }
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

    let suppressed_ineligible =
        config.suppress_ineligible_unless_confident && counting_against && !confident_exclusion;
    let verdict = if counting_against {
        if suppressed_ineligible {
            Verdict::PossiblyEligible
        } else {
            Verdict::LikelyIneligible
        }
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
        suppressed_ineligible,
    }
}

/// Kinds whose violations are decidable from a structured profile field and
/// may therefore count toward [`Verdict::LikelyIneligible`] under the safety
/// gate. Condition and medication slots stay supported for explanations but
/// are too coarse to exclude on their own.
const fn kind_can_exclude_confidently(kind: CriterionKind) -> bool {
    matches!(
        kind,
        CriterionKind::Age
            | CriterionKind::Sex
            | CriterionKind::Pregnancy
            | CriterionKind::LabValue
    )
}

/// A satisfied exclusion is never allowed to disqualify when the written
/// statement and the disqualifying predicate point in opposite directions.
///
/// Two cases: a *negated* exclusion ("no history of X"), and an *age*
/// exclusion that only carries a minimum ("at least 18 years"). The latter is
/// an inclusion requirement written in the exclusion section: an adult
/// satisfies it, so it must not make the trial ineligible.
fn conservative_exclusion(
    criterion: &Criterion,
    result: Evaluation,
    reason: String,
) -> (Evaluation, String) {
    if criterion.polarity != Polarity::Exclusion || result != Evaluation::Satisfied {
        return (result, reason);
    }
    if criterion.slots.negated {
        return (
            Evaluation::Unknown,
            format!("conservative: a satisfied negated exclusion never disqualifies ({reason})"),
        );
    }
    if criterion.kind == CriterionKind::Age {
        let bounds = parse_age_bounds(&criterion.text);
        if bounds.min.is_some() && bounds.max.is_none() {
            return (
                Evaluation::Unknown,
                format!(
                    "conservative: an age exclusion with only a minimum is an inclusion requirement ({reason})"
                ),
            );
        }
    }
    (result, reason)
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
///
/// A `non-` prefix stays attached to the word that follows it: `non-small` is
/// one token, not `non` + `small`, so a `small cell lung cancer` criterion
/// cannot match a `non-small cell lung cancer` profile. The prefix is part of
/// the concept, not a separate negation.
fn word_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            current.extend(character.to_lowercase());
        } else if !current.is_empty() {
            if character == '-' && current == "non" {
                current.push('-');
            } else {
                tokens.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// True when every token of `needle` appears in `haystack`.
fn tokens_cover(needle: &[String], haystack: &[String]) -> bool {
    !needle.is_empty() && needle.iter().all(|token| haystack.contains(token))
}

/// True when the two token lists share at least one token.
fn shares_token(left: &[String], right: &[String]) -> bool {
    left.iter().any(|token| right.contains(token))
}

/// Bare generic condition words that can never decide a criterion on their
/// own. A profile entry "gastrointestinal stromal tumor" contains `tumor`,
/// but a criterion slot of just `tumor` is not evidence that the patient has
/// the criterion's disease.
const GENERIC_CONDITION_TERMS: &[&str] = &[
    "cancer",
    "cancers",
    "condition",
    "conditions",
    "disease",
    "diseases",
    "illness",
    "illnesses",
    "malignancy",
    "malignancies",
    "neoplasm",
    "neoplasms",
    "tumor",
    "tumors",
    "tumour",
    "tumours",
];

/// True when every token of `term` is a bare generic condition word.
fn is_generic_condition_term(term: &str) -> bool {
    let tokens = word_tokens(term);
    !tokens.is_empty()
        && tokens
            .iter()
            .all(|token| GENERIC_CONDITION_TERMS.contains(&token.as_str()))
}

/// Evaluates a condition criterion.
///
/// Generic slots (`tumor`, `cancer`, ...) are dropped: they match almost any
/// oncology profile and can never prove the specific disease. When the
/// criterion can only count against the profile (an exclusion or a negated
/// inclusion), the slot must also be at least as specific as the profile
/// entry it matches: `lung cancer` does not exclude a `non-small cell lung
/// cancer` patient, and `small cell lung cancer` does not match through the
/// `non-` prefix.
fn evaluate_conditions(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let terms: Vec<String> = criterion
        .slots
        .conditions
        .iter()
        .filter(|term| !is_generic_condition_term(term))
        .cloned()
        .collect();
    if !criterion.slots.conditions.is_empty() && terms.is_empty() {
        return CriterionResult::unknown(
            "the criterion only names a bare generic condition (tumor, cancer, ...); not decisive",
            Some("conditions"),
        );
    }
    let require_specific = criterion.polarity == Polarity::Exclusion || criterion.slots.negated;
    evaluate_terms(&terms, &profile.conditions, "conditions", require_specific)
}

/// Biomarker words that describe a test result rather than name the gene.
const BIOMARKER_MODIFIERS: &[&str] = &[
    "amplification",
    "amplified",
    "burden",
    "carrier",
    "deletion",
    "duplication",
    "exon",
    "expression",
    "fusion",
    "fusions",
    "high",
    "insertion",
    "instability",
    "low",
    "methylation",
    "microsatellite",
    "mutant",
    "mutation",
    "mutational",
    "mutations",
    "negative",
    "positive",
    "rearrangement",
    "status",
    "suppression",
    "tumor",
    "type",
    "variant",
    "variants",
    "wild",
];

/// Evaluates a gene/variant criterion against the profile's biomarkers.
///
/// A profile without biomarker information leaves the criterion unknown; a
/// mismatch is also unknown, never violated, because a gene panel is not
/// exhaustive evidence of absence. Only a positive shared gene/variant is
/// satisfied.
fn evaluate_biomarker(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    if criterion.slots.biomarkers.is_empty() {
        return CriterionResult::unknown(
            "the criterion has no biomarker slot to match",
            Some("biomarkers"),
        );
    }
    if profile.biomarkers.is_empty() {
        return CriterionResult::unknown(
            "the profile does not provide biomarker information",
            Some("biomarkers"),
        );
    }
    let mut partial = false;
    for term in &criterion.slots.biomarkers {
        let all_tokens = word_tokens(term);
        let specific: Vec<String> = all_tokens
            .iter()
            .filter(|token| !BIOMARKER_MODIFIERS.contains(&token.as_str()))
            .cloned()
            .collect();
        let needle = if specific.is_empty() {
            all_tokens.clone()
        } else {
            specific
        };
        for candidate in &profile.biomarkers {
            let haystack = word_tokens(candidate);
            if !tokens_cover(&needle, &haystack) {
                if shares_token(&needle, &haystack) {
                    partial = true;
                }
                continue;
            }
            // Symmetry invariant: both sides must be wild/negative or
            // neither, otherwise the polarity differs and the entry is
            // skipped (Unknown).
            let criterion_wild_or_negative = all_tokens
                .iter()
                .any(|token| token == "wild" || token == "negative");
            let profile_wild_or_negative = haystack
                .iter()
                .any(|token| token == "wild" || token == "negative");
            if profile_wild_or_negative && !criterion_wild_or_negative {
                continue;
            }
            if criterion_wild_or_negative && !profile_wild_or_negative {
                continue;
            }
            return CriterionResult::satisfied(
                format!("matched profile biomarkers entry \"{candidate}\""),
                Some("biomarkers"),
            );
        }
    }
    if partial {
        CriterionResult::unknown(
            "only a partial token match in the profile biomarkers; not confirmed",
            Some("biomarkers"),
        )
    } else {
        CriterionResult::unknown(
            "no profile biomarkers entry matches the criterion",
            Some("biomarkers"),
        )
    }
}

/// Matches criterion terms against a profile list.
///
/// A full match requires the criterion tokens to be covered by one profile
/// entry. Partial overlap, an empty profile list and no overlap all stay
/// unknown: a free-text profile entry can never prove absence.
///
/// With `require_specific` the matching entry must also be no more specific
/// than the criterion term, counted in tokens. That is the safe direction for
/// a criterion that can only count *against* the profile: a broader slot
/// (`lung cancer`) must not exclude a narrower profile entry (`non-small cell
/// lung cancer`).
fn evaluate_terms(
    terms: &[String],
    profile_terms: &[String],
    field: &str,
    require_specific: bool,
) -> CriterionResult {
    if terms.is_empty() {
        return CriterionResult::unknown(
            "the criterion has no condition or drug slots to match",
            None,
        );
    }
    let mut partial = false;
    let mut less_specific = false;
    for term in terms {
        let needle = word_tokens(term);
        for candidate in profile_terms {
            let haystack = word_tokens(candidate);
            if tokens_cover(&needle, &haystack) {
                if require_specific && needle.len() < haystack.len() {
                    less_specific = true;
                    continue;
                }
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
    if less_specific {
        CriterionResult::unknown(
            format!(
                "the criterion term is less specific than the profile {field}; an exclusion needs an equally or more specific term"
            ),
            Some(field),
        )
    } else if partial {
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

/// True when any token equals one of `words`.
fn tokens_contain_any(tokens: &[String], words: &[&str]) -> bool {
    tokens.iter().any(|token| words.contains(&token.as_str()))
}

fn is_year_unit(token: &str) -> bool {
    matches!(token, "year" | "years" | "yr" | "yrs")
}

fn is_age_word(token: &str) -> bool {
    matches!(token, "age" | "aged" | "between")
}

fn is_max_word(token: &str) -> bool {
    matches!(
        token,
        "under" | "below" | "younger" | "less" | "max" | "maximum" | "≤" | "<"
    )
}

/// Whether the tokens around an age-shaped number are about a person's age
/// and not about a duration, a relative, a consent clause or a lab qualifier.
///
/// This is the guard that keeps "5 years free of malignancy", "5 years of
/// treatment", "sudden death under 40 years old in first-degree relatives",
/// "consent ... under the age of 20 years" and "creatinine >= 50 mL/min for
/// patients > 65 years" from becoming age criteria.
fn age_context_allows(tokens: &[String], index: usize) -> bool {
    if tokens.iter().any(|token| token == "consent")
        && tokens.iter().any(|token| {
            matches!(
                token.as_str(),
                "consent" | "guardian" | "representative" | "japan"
            )
        })
    {
        return false;
    }
    // A lab unit plus "for patients" makes the number a qualifier of the lab
    // value ("creatinine >= 50 mL/min for patients > 65 years"), not the age
    // criterion itself.
    let before_five = &tokens[index.saturating_sub(5)..index];
    let has_lab_unit = tokens.iter().any(|token| {
        matches!(
            token.as_str(),
            "ml" | "min" | "mg" | "dl" | "mmol" | "cells"
        )
    });
    if has_lab_unit
        && before_five
            .iter()
            .any(|token| matches!(token.as_str(), "for" | "patient" | "patients"))
    {
        return false;
    }
    let start = index.saturating_sub(14);
    let end = tokens.len().min(index + 14);
    let window = &tokens[start..end];
    let hard_ban = tokens_contain_any(
        window,
        &[
            "treatment",
            "therapy",
            "therapies",
            "free",
            "since",
            "remission",
            "recurrence",
            "interval",
            "relative",
            "relatives",
            "family",
            "guardian",
            "representative",
            "consent",
            "postmenopausal",
            "menopausal",
            "childbearing",
            "amenorrheic",
            "duration",
            "previously",
            "survival",
            "follow",
            "experience",
            "dosing",
            "evidence",
            "menses",
            "lansky",
            "karnofsky",
            "ecog",
            "kg",
        ],
    ) || contains_pair(window, "prior", "to");
    if hard_ban {
        return false;
    }
    let malignancy = window.iter().any(|token| {
        matches!(
            token.as_str(),
            "malignancy"
                | "malignancies"
                | "cancer"
                | "cancers"
                | "tumor"
                | "tumors"
                | "tumour"
                | "tumours"
                | "carcinoma"
                | "neoplasm"
                | "neoplasms"
                | "melanoma"
        )
    });
    let soft_ban = window
        .iter()
        .any(|token| matches!(token.as_str(), "prior" | "before" | "after" | "ago"));
    !(soft_ban && malignancy)
}

/// The second number of an age range (`18-75`, `18 to 75`, `between 18 and
/// 75`) and the normalized `(low, high)` bounds.
fn age_range_partner(tokens: &[String], index: usize) -> Option<(usize, u32, u32)> {
    let first = tokens[index].parse::<u32>().ok()?;
    if first > 120 {
        return None;
    }
    let limit = tokens.len().min(index + 4);
    for partner_index in index + 1..limit {
        let Ok(second) = tokens[partner_index].parse::<u32>() else {
            if !matches!(tokens[partner_index].as_str(), "to" | "through" | "and") {
                return None;
            }
            continue;
        };
        if second > 120 {
            return None;
        }
        let before = &tokens[index.saturating_sub(3)..index];
        let anchored = before.iter().any(|token| is_age_word(token))
            || tokens
                .get(partner_index + 1)
                .is_some_and(|token| is_year_unit(token));
        if !anchored {
            return None;
        }
        return Some(if first <= second {
            (partner_index, first, second)
        } else {
            (partner_index, second, first)
        });
    }
    None
}

/// Whether one number is anchored as an age: an age word next to it, or a
/// year unit with an old/older/above/below word or a comparator around it.
fn age_number_is_anchored(tokens: &[String], index: usize) -> bool {
    let before = &tokens[index.saturating_sub(3)..index];
    let age_before = before.iter().any(|token| is_age_word(token));
    let next_is_year = tokens
        .get(index + 1)
        .is_some_and(|token| is_year_unit(token));
    let after = &tokens[index + 1..tokens.len().min(index + 6)];
    let age_after = after.iter().any(|token| {
        matches!(
            token.as_str(),
            "age" | "old" | "older" | "younger" | "above" | "below"
        )
    });
    let comparator_before = before.iter().any(|token| {
        matches!(
            token.as_str(),
            "under"
                | "below"
                | "younger"
                | "less"
                | "max"
                | "maximum"
                | "over"
                | "above"
                | "older"
                | "greater"
                | "least"
                | "minimum"
                | ">"
                | "<"
                | "≥"
                | "≤"
                | "="
        )
    });
    age_before || (next_is_year && (age_after || comparator_before))
}

/// Whether a number says a maximum rather than a minimum.
fn single_age_says_max(tokens: &[String], index: usize) -> bool {
    let before = &tokens[index.saturating_sub(4)..index];
    let after = &tokens[index + 1..tokens.len().min(index + 8)];
    before.iter().any(|token| is_max_word(token))
        || after
            .iter()
            .any(|token| matches!(token.as_str(), "younger" | "less" | "under" | "below"))
        || contains_pair(before, "no", "older")
        || contains_pair(before, "up", "to")
}

/// Extracts an age range from criterion text.
///
/// Only explicit age constructions count: `age 18 to 75`, `18-75 years`,
/// `between 18 and 75 years`, `>= 18 years`, `at least 18 years old`,
/// `18 years or older`, `under 18 years`. A number that merely appears near
/// `years` in a duration, family-history or consent sentence is not an age
/// limit. Bounds are inclusive, which widens strict comparators and therefore
/// errs toward not excluding.
fn parse_age_bounds(text: &str) -> AgeBounds {
    let tokens = lex(text);
    if contains_pair(&tokens, "any", "age") {
        return AgeBounds {
            min: Some(0),
            max: Some(120),
        };
    }
    let mut min: Option<u32> = None;
    let mut max: Option<u32> = None;
    let mut used = vec![false; tokens.len()];
    for index in 0..tokens.len() {
        if used[index] {
            continue;
        }
        let Ok(value) = tokens[index].parse::<u32>() else {
            continue;
        };
        if value > 120 {
            continue;
        }
        if let Some((partner, low, high)) = age_range_partner(&tokens, index)
            && age_context_allows(&tokens, index)
            && age_context_allows(&tokens, partner)
        {
            min = Some(min.map_or(low, |current: u32| current.min(low)));
            max = Some(max.map_or(high, |current: u32| current.max(high)));
            used[index] = true;
            used[partner] = true;
            continue;
        }
        if !age_number_is_anchored(&tokens, index) || !age_context_allows(&tokens, index) {
            continue;
        }
        if single_age_says_max(&tokens, index) {
            max = Some(max.map_or(value, |current: u32| current.max(value)));
        } else {
            min = Some(min.map_or(value, |current: u32| current.min(value)));
        }
        used[index] = true;
    }
    if let (Some(low), Some(high)) = (min, max)
        && low > high
    {
        return AgeBounds {
            min: Some(high),
            max: Some(low),
        };
    }
    AgeBounds { min, max }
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

/// How a pregnancy-kind criterion's text constrains the pregnancy field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PregnancyExpectation {
    /// The text positively requires the participant to be pregnant.
    Pregnant,
    /// The text requires the participant not to be pregnant.
    NotPregnant,
    /// The text asks for an action or commitment the profile cannot verify
    /// (contraception, pregnancy testing, counselling, pregnancy prevention).
    Unverifiable,
    /// The text mentions pregnancy without stating a clear requirement.
    Ambiguous,
}

/// Words that describe a plan or intention to become pregnant. They are not
/// evidence of current pregnancy and not something the profile records.
const PREGNANCY_PLAN_WORDS: &[&str] = &[
    "attempt",
    "attempting",
    "desire",
    "desires",
    "intend",
    "intends",
    "intent",
    "intention",
    "intentions",
    "plan",
    "planned",
    "planning",
    "plans",
    "trying",
    "wish",
    "wishes",
];

const PREGNANCY_STATUS_NEGATIONS: &[&str] = &["not", "no", "never", "without", "cannot", "non"];
const PREGNANCY_NEGATION_FILLERS: &[&str] = &[
    "a",
    "already",
    "an",
    "be",
    "been",
    "being",
    "currently",
    "longer",
    "now",
    "to",
    "too",
    "yet",
];
const PREGNANCY_NOUN_NEGATIONS: &[&str] = &["no", "without", "absence", "absent", "negative"];
const PREGNANCY_NOUN_FILLERS: &[&str] = &[
    "a",
    "any",
    "clinical",
    "current",
    "documented",
    "evidence",
    "for",
    "of",
    "sign",
    "signs",
];
const PREGNANCY_NOUN_DESCRIPTORS: &[&str] = &[
    "confirmed",
    "current",
    "documented",
    "ectopic",
    "healthy",
    "intrauterine",
    "live",
    "multiple",
    "ongoing",
    "required",
    "single",
    "singleton",
    "term",
    "triplet",
    "twin",
    "uterine",
    "viable",
];
const PREGNANCY_NON_REQUIREMENT_PRECEDERS: &[&str] = &[
    "become",
    "becomes",
    "becoming",
    "if",
    "once",
    "suspect",
    "suspects",
    "suspecting",
    "unless",
    "when",
    "while",
];

/// True for `pregnant`, `pregnancy`, `non-pregnant`, and `nonpregnant`.
fn is_pregnancy_word(token: &str) -> bool {
    let core = token
        .strip_prefix("non")
        .map_or(token, |rest| rest.strip_prefix('-').unwrap_or(rest));
    core.starts_with("pregnan")
}

fn is_test_word(token: &str) -> bool {
    token.starts_with("test") || token.starts_with("screen")
}

/// Whether the pregnancy word at `index` is part of a pregnancy-test phrase
/// ("pregnancy test", "pregnancy testing", "test for pregnancy").
fn pregnancy_test_near(tokens: &[String], index: usize) -> bool {
    if tokens
        .get(index + 1)
        .is_some_and(|token| is_test_word(token))
        || tokens
            .get(index + 2)
            .is_some_and(|token| is_test_word(token))
        || tokens
            .get(index + 3)
            .is_some_and(|token| is_test_word(token))
    {
        return true;
    }
    if index > 0 && is_test_word(&tokens[index - 1]) {
        return true;
    }
    index > 1 && tokens[index - 1] == "for" && is_test_word(&tokens[index - 2])
}

fn has_pregnancy_test_mention(tokens: &[String]) -> bool {
    tokens
        .iter()
        .enumerate()
        .any(|(index, token)| is_pregnancy_word(token) && pregnancy_test_near(tokens, index))
}

/// Returns `(negated_positive, positive)` for a "positive pregnancy test".
fn positive_test_status(tokens: &[String]) -> (bool, bool) {
    let mut negated = false;
    let mut positive = false;
    for (index, token) in tokens.iter().enumerate() {
        if !is_pregnancy_word(token) || !pregnancy_test_near(tokens, index) {
            continue;
        }
        let start = index.saturating_sub(4);
        let end = (index + 5).min(tokens.len());
        for (marker, word) in tokens.iter().enumerate().take(end).skip(start) {
            if word != "positive" {
                continue;
            }
            let negation_start = marker.saturating_sub(5);
            let is_negated = tokens[negation_start..marker]
                .iter()
                .any(|candidate| PREGNANCY_STATUS_NEGATIONS.contains(&candidate.as_str()));
            if is_negated {
                negated = true;
            } else {
                positive = true;
            }
        }
    }
    (negated, positive)
}

/// True for "negative pregnancy test", "pregnancy test is negative", and
/// "must not have a positive pregnancy test".
fn has_negative_pregnancy_test(tokens: &[String], negated_positive: bool) -> bool {
    if negated_positive {
        return true;
    }
    for (index, token) in tokens.iter().enumerate() {
        if token == "negative" {
            let end = (index + 7).min(tokens.len());
            for (offset, candidate) in tokens[index + 1..end].iter().enumerate() {
                if is_pregnancy_word(candidate) && pregnancy_test_near(tokens, index + 1 + offset) {
                    return true;
                }
            }
            if tokens.get(index + 1).is_some_and(|word| word == "for")
                && tokens
                    .get(index + 2)
                    .is_some_and(|word| is_pregnancy_word(word))
            {
                return true;
            }
        }
        if is_pregnancy_word(token) && pregnancy_test_near(tokens, index) {
            let end = (index + 5).min(tokens.len());
            if tokens[index + 1..end].iter().any(|word| word == "negative") {
                return true;
            }
        }
    }
    false
}

/// Whether a negation marker in `markers` precedes `index` with only
/// `fillers` in between.
fn preceded_by_negation(
    tokens: &[String],
    index: usize,
    markers: &[&str],
    fillers: &[&str],
) -> bool {
    let start = index.saturating_sub(4);
    tokens[start..index]
        .iter()
        .enumerate()
        .rev()
        .any(|(offset, word)| {
            let marker_index = start + offset;
            markers.contains(&word.as_str())
                && tokens[marker_index + 1..index]
                    .iter()
                    .all(|between| fillers.contains(&between.as_str()))
        })
}

fn has_negative_pregnancy_status(tokens: &[String]) -> bool {
    let prefixed = tokens
        .iter()
        .any(|token| token.starts_with("non") && is_pregnancy_word(token))
        || tokens
            .windows(2)
            .any(|pair| pair[0] == "non" && is_pregnancy_word(&pair[1]));
    if prefixed {
        return true;
    }
    for (index, token) in tokens.iter().enumerate() {
        if !is_pregnancy_word(token) {
            continue;
        }
        if matches!(token.as_str(), "pregnant" | "pregnancy")
            && preceded_by_negation(
                tokens,
                index,
                PREGNANCY_STATUS_NEGATIONS,
                PREGNANCY_NEGATION_FILLERS,
            )
        {
            return true;
        }
        if token == "pregnancy"
            && preceded_by_negation(
                tokens,
                index,
                PREGNANCY_NOUN_NEGATIONS,
                PREGNANCY_NOUN_FILLERS,
            )
        {
            return true;
        }
    }
    false
}

fn has_pregnancy_plan(tokens: &[String]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        if !PREGNANCY_PLAN_WORDS.contains(&token.as_str()) {
            continue;
        }
        let start = index.saturating_sub(4);
        let end = (index + 5).min(tokens.len());
        if tokens[start..end]
            .iter()
            .any(|word| is_pregnancy_word(word))
        {
            return true;
        }
    }
    false
}

fn has_pregnancy_guidance(tokens: &[String]) -> bool {
    let counsel = tokens
        .iter()
        .any(|token| token.starts_with("counsel") || token.starts_with("precaution"));
    let report = tokens
        .iter()
        .any(|token| matches!(token.as_str(), "inform" | "notify" | "report"));
    let clinician = tokens.iter().any(|token| {
        matches!(
            token.as_str(),
            "physician" | "doctor" | "staff" | "investigator" | "monitor"
        )
    });
    counsel || (report && clinician)
}

fn has_unverifiable_pregnancy_action(tokens: &[String], generic_test: bool) -> bool {
    let contraception = tokens.iter().any(|token| token.starts_with("contracept"))
        || contains_pair(tokens, "birth", "control");
    tokens.iter().any(|token| {
        token.starts_with("prevent")
            || token.starts_with("avoid")
            || token.starts_with("counsel")
            || token.starts_with("precaution")
    }) || contraception
        || has_pregnancy_plan(tokens)
        || has_pregnancy_guidance(tokens)
        || generic_test
}

fn has_positive_pregnancy_status(tokens: &[String]) -> bool {
    for (index, token) in tokens.iter().enumerate() {
        if token == "pregnancy" {
            if index > 0 && PREGNANCY_NOUN_DESCRIPTORS.contains(&tokens[index - 1].as_str()) {
                return true;
            }
            if tokens.get(index + 1).is_some_and(|word| {
                matches!(
                    word.as_str(),
                    "confirmed" | "required" | "require" | "requires"
                )
            }) {
                return true;
            }
            if tokens.get(index + 1).is_some_and(|word| word == "is")
                && tokens
                    .get(index + 2)
                    .is_some_and(|word| matches!(word.as_str(), "required" | "confirmed"))
            {
                return true;
            }
            if index >= 2
                && tokens[index - 1] == "of"
                && matches!(
                    tokens[index - 2].as_str(),
                    "week" | "weeks" | "month" | "months" | "trimester"
                )
            {
                return true;
            }
            if tokens
                .get(index + 1)
                .is_some_and(|word| matches!(word.as_str(), "at" | "between"))
                && tokens[index + 1..(index + 4).min(tokens.len())]
                    .iter()
                    .any(|word| word.chars().all(|character| character.is_ascii_digit()))
            {
                return true;
            }
        }
        if token == "pregnant"
            && !(index > 0
                && PREGNANCY_NON_REQUIREMENT_PRECEDERS.contains(&tokens[index - 1].as_str()))
        {
            return true;
        }
    }
    false
}

/// Classifies what a pregnancy-kind criterion asks of the pregnancy field.
///
/// "Must be pregnant" is inferred only from positive pregnant-only wording.
/// Contraception, pregnancy testing, counselling and prevention programmes are
/// actions the profile cannot verify, so they stay unknown rather than
/// becoming a false pregnancy requirement.
fn pregnancy_expectation(tokens: &[String]) -> PregnancyExpectation {
    let (negated_positive_test, positive_test) = positive_test_status(tokens);
    let negative_test = has_negative_pregnancy_test(tokens, negated_positive_test);
    let generic_test = has_pregnancy_test_mention(tokens) && !negative_test && !positive_test;
    if has_unverifiable_pregnancy_action(tokens, generic_test) {
        return PregnancyExpectation::Unverifiable;
    }
    if negative_test || has_negative_pregnancy_status(tokens) {
        return PregnancyExpectation::NotPregnant;
    }
    if positive_test || has_positive_pregnancy_status(tokens) {
        return PregnancyExpectation::Pregnant;
    }
    PregnancyExpectation::Ambiguous
}

fn evaluate_pregnancy(criterion: &Criterion, profile: &PatientProfile) -> CriterionResult {
    let tokens = word_tokens(&criterion.text);
    if !tokens.iter().any(|token| is_pregnancy_word(token)) {
        return CriterionResult::unknown(
            "pregnancy status could not be extracted from the criterion",
            Some("pregnant"),
        );
    }
    match pregnancy_expectation(&tokens) {
        PregnancyExpectation::Unverifiable => CriterionResult::unknown(
            "the criterion asks for a pregnancy-related action or commitment the profile cannot verify",
            Some("pregnant"),
        ),
        PregnancyExpectation::Ambiguous => CriterionResult::unknown(
            "the criterion does not state an unambiguous pregnancy requirement",
            Some("pregnant"),
        ),
        expectation => {
            let expects_pregnant = expectation == PregnancyExpectation::Pregnant;
            let requirement = if expects_pregnant {
                "pregnancy"
            } else {
                "not being pregnant"
            };
            match profile.pregnant {
                None => CriterionResult::unknown(
                    "the profile does not provide pregnancy status",
                    Some("pregnant"),
                ),
                Some(pregnant) if pregnant == expects_pregnant => CriterionResult::satisfied(
                    format!("the profile meets the criterion requirement of {requirement}"),
                    Some("pregnant"),
                ),
                Some(pregnant) => CriterionResult::violated(
                    format!(
                        "the criterion requires {requirement} and the profile pregnancy status is {pregnant}"
                    ),
                    Some("pregnant"),
                ),
            }
        }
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
        AgeBounds, Evaluation, MAY_BE_ELIGIBLE_WORDING, MatchConfig, Verdict, age_range_partner,
        approx_eq, evaluate_criterion, evaluate_ruleset, has_negative_pregnancy_status,
        has_negative_pregnancy_test, has_positive_pregnancy_status, has_pregnancy_guidance,
        has_pregnancy_plan, is_pregnancy_word, lex, may_be_eligible_wording, parse_age_bounds,
        parse_ecog_max, positive_test_status, pregnancy_test_near, word_tokens,
    };
    use crate::criterion::{Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet};
    use crate::explanation::explain;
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
            biomarkers: Vec::new(),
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

    fn lab_comparator_rule(comparator: LabComparator, threshold: f64) -> Criterion {
        let mut rule = criterion(CriterionKind::LabValue, "creatinine lab check");
        rule.slots.lab = Some(LabCheck {
            name: "creatinine".to_string(),
            comparator,
            threshold,
            unit: "mg/dL".to_string(),
        });
        rule
    }

    fn tokens_of(text: &str) -> Vec<String> {
        word_tokens(text)
    }

    fn assert_pregnancy_reason(text: &str, expected: &str) {
        let rule = criterion(CriterionKind::Pregnancy, text);
        for pregnant in [Some(false), Some(true)] {
            let candidate = PatientProfile {
                pregnant,
                ..profile()
            };
            let result = evaluate_criterion(&rule, &candidate);
            assert_eq!(
                result.result,
                Evaluation::Unknown,
                "unknown expected: {text} (pregnant={pregnant:?})"
            );
            assert!(
                result.reason.contains(expected),
                "{text} (pregnant={pregnant:?}): reason {:?} should contain {expected:?}",
                result.reason
            );
        }
    }

    #[test]
    fn non_age_durations_and_qualifiers_do_not_become_age_bounds() {
        for text in [
            "No clinically significant cardiovascular disease < 1 year prior to study",
            "No spontaneous menses >= 1 year, or",
            "No menses for < 1 year with follicle-stimulating hormone (FSH) and estradiol levels in postmenopausal range",
            "Women of childbearing potential are those who are < 60 years old",
            "Body weight of > 40 kg or greater at screening for subjects less than 18 years of age",
            "Performance Status: Lansky (for participants 10 years of age or younger) or Karnofsky (for participants older than 10 years) performance score greater than 50",
        ] {
            assert_eq!(parse_age_bounds(text), AgeBounds::default(), "{text}");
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

    fn assert_pregnancy_outcomes(
        text: &str,
        expected_not_pregnant: Evaluation,
        expected_pregnant: Evaluation,
    ) {
        let rule = criterion(CriterionKind::Pregnancy, text);
        let not_pregnant = PatientProfile {
            pregnant: Some(false),
            ..profile()
        };
        let pregnant = PatientProfile {
            pregnant: Some(true),
            ..profile()
        };
        let unknown = PatientProfile {
            pregnant: None,
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &not_pregnant).result,
            expected_not_pregnant,
            "not pregnant: {text}"
        );
        assert_eq!(
            evaluate_criterion(&rule, &pregnant).result,
            expected_pregnant,
            "pregnant: {text}"
        );
        assert_eq!(
            evaluate_criterion(&rule, &unknown).result,
            Evaluation::Unknown,
            "pregnancy status unknown: {text}"
        );
    }

    #[test]
    fn pregnancy_contraception_and_testing_requests_are_unknown() {
        for text in [
            "Use an adequate method of contraception to prevent pregnancy (such as a double-barrier method or hormonal); 2.",
            "FCBP must also agree to ongoing pregnancy testing",
            "Must agree to use contraception to prevent pregnancy",
            "Must agree to avoid pregnancy",
            "Must agree to use birth control",
            "Requesting a pregnancy test",
            "Be willing to have a pregnancy test",
            "Willing to comply with the Celgene pregnancy prevention programme",
            "Should a woman become pregnant or suspect she is pregnant while participating in this study, she must inform her treating physician immediately.",
        ] {
            assert_pregnancy_outcomes(text, Evaluation::Unknown, Evaluation::Unknown);
        }
    }

    #[test]
    fn pregnancy_negative_status_requires_not_being_pregnant() {
        for text in [
            "Must not be pregnant",
            "Not currently pregnant",
            "Non-pregnant",
            "Must have a negative pregnancy test",
            "Negative urine or blood pregnancy test",
            "Pregnancy test negative",
            "Must not have a positive pregnancy test",
            "Females cannot be pregnant or breast-feeding",
        ] {
            assert_pregnancy_outcomes(text, Evaluation::Satisfied, Evaluation::Violated);
        }
    }

    #[test]
    fn pregnancy_positive_wording_requires_pregnancy() {
        for text in [
            "Must be pregnant",
            "Pregnant women only",
            "Pregnancy required",
            "Pregnancy is required",
            "Currently pregnant",
            "Women who are pregnant",
            "Positive pregnancy test",
            "Must have a positive pregnancy test",
            "Singleton pregnancy",
        ] {
            assert_pregnancy_outcomes(text, Evaluation::Violated, Evaluation::Satisfied);
        }
    }

    #[test]
    fn pregnancy_ambiguous_or_unverifiable_wording_is_unknown() {
        for text in [
            "Pregnancy",
            "Documentation that the registry drug was taken during pregnancy",
            "Pregnancy precautions",
            "Pre-pregnancy BMI equal or greater than 40",
            "No plans to become pregnant",
            "Must not become pregnant",
        ] {
            assert_pregnancy_outcomes(text, Evaluation::Unknown, Evaluation::Unknown);
        }
    }

    #[test]
    fn pregnancy_slot_negation_does_not_double_negate() {
        for text in [
            "Must not be pregnant",
            "Not currently pregnant",
            "Non-pregnant",
            "Negative pregnancy test",
            "Pregnancy/Nursing Status: Non-pregnant and non-breast-feeding.",
        ] {
            let mut rule = criterion(CriterionKind::Pregnancy, text);
            rule.slots.negated = true;
            let not_pregnant = PatientProfile {
                pregnant: Some(false),
                ..profile()
            };
            let pregnant = PatientProfile {
                pregnant: Some(true),
                ..profile()
            };
            assert_eq!(
                evaluate_criterion(&rule, &not_pregnant).result,
                Evaluation::Satisfied,
                "not pregnant: {text}"
            );
            assert_eq!(
                evaluate_criterion(&rule, &pregnant).result,
                Evaluation::Violated,
                "pregnant: {text}"
            );
        }
        for text in ["No plans to become pregnant", "Must not become pregnant"] {
            let mut rule = criterion(CriterionKind::Pregnancy, text);
            rule.slots.negated = true;
            assert_pregnancy_outcomes(text, Evaluation::Unknown, Evaluation::Unknown);
            assert_eq!(
                evaluate_criterion(&rule, &profile()).result,
                Evaluation::Unknown,
                "not pregnant with slot negation: {text}"
            );
            let pregnant = PatientProfile {
                pregnant: Some(true),
                ..profile()
            };
            assert_eq!(
                evaluate_criterion(&rule, &pregnant).result,
                Evaluation::Unknown,
                "pregnant with slot negation: {text}"
            );
        }
    }

    #[test]
    fn served_contraception_and_testing_inclusions_do_not_violate_non_pregnant_profile() {
        let non_pregnant = PatientProfile {
            age_days: Some(30 * 365),
            sex: Some(Sex::Female),
            pregnant: Some(false),
            ..profile()
        };
        let served = [
            (
                "NCT01952340",
                "Use an adequate method of contraception to prevent pregnancy (such as a double-barrier method or hormonal); 2.",
                0.11_f32,
            ),
            (
                "NCT01254617",
                "FCBP must also agree to ongoing pregnancy testing",
                0.43_f32,
            ),
            (
                "NCT01254617",
                "all patients must be counseled by a trained counselor every 28 days about pregnancy precautions and risks of fetal exposure",
                0.11_f32,
            ),
        ];
        for (nct, text, confidence) in served {
            let mut criterion =
                Criterion::new(1, Polarity::Inclusion, CriterionKind::Pregnancy, text);
            criterion.confidence = confidence;
            let mut rules = RuleSet::new(nct);
            rules.criteria.push(criterion);
            let outcome = evaluate_ruleset(&rules, &non_pregnant, &MatchConfig::default());
            assert_eq!(
                outcome.reasons[0].result,
                Evaluation::Unknown,
                "{nct}: {text}"
            );
            assert_eq!(outcome.violated_count, 0, "{nct}: {text}");
            assert_eq!(outcome.unknown_count, 1, "{nct}: {text}");
            assert_eq!(outcome.verdict, Verdict::LikelyEligible, "{nct}: {text}");
        }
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
        let config = MatchConfig {
            suppress_ineligible_unless_confident: false,
            ..MatchConfig::default()
        };
        let outcome = evaluate_ruleset(&rules, &asthmatic, &config);
        assert_eq!(outcome.verdict, Verdict::LikelyIneligible);
        assert_eq!(outcome.violated_count, 1);
        assert!(!outcome.suppressed_ineligible);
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
            ..MatchConfig::default()
        };
        let outcome = evaluate_ruleset(&rules, &profile(), &strict);
        assert_eq!(outcome.verdict, Verdict::PossiblyEligible);
        assert_eq!(outcome.unknown_count, 3);
        assert_eq!(outcome.violated_count, 0);

        let relaxed = MatchConfig {
            max_unknown_for_likely: 3,
            ..MatchConfig::default()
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

    fn older_profile() -> PatientProfile {
        PatientProfile {
            age_days: Some(50 * 365),
            ..profile()
        }
    }

    #[test]
    fn another_lung_cancer_subtype_does_not_exclude_a_lung_cancer_patient() {
        // Replay cause: the exclusion "Patients diagnosed with another lung
        // cancer subtype" carries the slot `lung cancer`, which every
        // non-small-cell profile satisfies. The slot is less specific than
        // the profile condition, so it must not exclude.
        let mut rule = criterion(
            CriterionKind::Condition,
            "Patients diagnosed with another lung cancer subtype",
        );
        rule.polarity = Polarity::Exclusion;
        rule.slots.conditions = vec!["lung cancer".to_string()];
        let nsclc = PatientProfile {
            conditions: vec!["non-small cell lung cancer".to_string()],
            ..profile()
        };
        let result = evaluate_criterion(&rule, &nsclc);
        assert_eq!(result.result, Evaluation::Unknown);
        assert!(result.reason.contains("less specific"));
    }

    #[test]
    fn small_cell_carcinoma_does_not_match_through_the_non_prefix() {
        // Replay cause: "Histologically confirmed small cell lung cancer" was
        // satisfied by a non-small-cell profile because `non-small`
        // tokenized to `non` + `small`.
        let mut rule = criterion(
            CriterionKind::Condition,
            "Histologically confirmed small cell lung cancer",
        );
        rule.polarity = Polarity::Exclusion;
        rule.slots.conditions = vec!["small cell lung cancer".to_string()];
        let nsclc = PatientProfile {
            conditions: vec!["non-small cell lung cancer".to_string()],
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &nsclc).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn qtc_risk_text_is_not_an_age_limit() {
        // Replay cause: an age maximum was read from a QTc-risk criterion
        // ("sudden death under 40 years old in first-degree relatives").
        let text = "Any possible factors increasing the risk of QTc extending or leading to \
                    arrhythmia, such as heart failure, hypokalemia, congenital long QT syndrome, \
                    any first degree relative suffered from long QT syndrome or undertook \
                    unexplained sudden death under 40 years old, or taking any drug leading to \
                    a longer QTc.";
        assert_eq!(parse_age_bounds(text), AgeBounds::default());
        assert_eq!(
            evaluate_criterion(&criterion(CriterionKind::Age, text), &older_profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn five_years_free_of_malignancy_is_not_an_age_limit() {
        // Replay cause: "Patient who are at least 5 years free of melanoma"
        // became an age minimum, and the negated inclusion then violated.
        let text =
            "Patient who are at least 5 years free of melanoma will be eligible for this study";
        assert_eq!(parse_age_bounds(text), AgeBounds::default());
        let mut rule = criterion(CriterionKind::Age, text);
        rule.slots.negated = true;
        assert_eq!(
            evaluate_criterion(&rule, &older_profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn bare_tumor_slot_never_decides_a_condition() {
        // Replay cause: "No tumor that can be completely resected" carries
        // the slot `tumor`; a GIST profile contains that token, so the
        // negated inclusion was violated.
        let mut rule = criterion(
            CriterionKind::Condition,
            "No tumor that can be completely resected",
        );
        rule.slots.conditions = vec!["tumor".to_string()];
        rule.slots.negated = true;
        let gist = PatientProfile {
            conditions: vec!["gastrointestinal stromal tumor".to_string()],
            ..profile()
        };
        let result = evaluate_criterion(&rule, &gist);
        assert_eq!(result.result, Evaluation::Unknown);
        assert!(result.reason.contains("generic"));
    }

    #[test]
    fn non_pregnant_age_criterion_keeps_its_bound_direction() {
        // "non-pregnant" marks the criterion negated; the age bound is still
        // a minimum and must not be flipped into a violation.
        let mut rule = criterion(
            CriterionKind::Age,
            "Men and non-pregnant women >= 18 years of age",
        );
        rule.slots.negated = true;
        assert_eq!(
            evaluate_criterion(&rule, &older_profile()).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn age_exclusion_with_only_a_minimum_never_disqualifies() {
        let mut rule = criterion(CriterionKind::Age, "At least 18 years of age");
        rule.polarity = Polarity::Exclusion;
        let rules = RuleSet {
            trial_nct: "NCT00000005".to_string(),
            criteria: vec![rule],
        };
        let outcome = evaluate_ruleset(&rules, &older_profile(), &MatchConfig::default());
        assert_eq!(outcome.violated_count, 0);
        assert_eq!(outcome.verdict, Verdict::LikelyEligible);
    }

    #[test]
    fn age_and_younger_is_a_maximum() {
        let mut rule = criterion(
            CriterionKind::Age,
            "Participants 18 years of age and younger should have a blood pressure below the 95th percentile",
        );
        rule.polarity = Polarity::Exclusion;
        assert_eq!(
            evaluate_criterion(&rule, &older_profile()).result,
            Evaluation::Violated
        );
    }

    #[test]
    fn safety_gate_suppresses_a_condition_exclusion_by_default() {
        let mut rule = criterion(CriterionKind::Condition, "History of asthma");
        rule.polarity = Polarity::Exclusion;
        rule.slots.conditions = vec!["asthma".to_string()];
        let rules = RuleSet {
            trial_nct: "NCT00000006".to_string(),
            criteria: vec![rule],
        };
        let asthmatic = PatientProfile {
            conditions: vec!["asthma".to_string()],
            ..profile()
        };
        let outcome = evaluate_ruleset(&rules, &asthmatic, &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::PossiblyEligible);
        assert_eq!(outcome.violated_count, 1);
        assert!(outcome.suppressed_ineligible);
        let explanation = explain(&outcome).render();
        assert!(explanation.contains("exclusion suppressed"));
    }

    #[test]
    fn safety_gate_keeps_a_confident_age_exclusion() {
        let mut rule = criterion(CriterionKind::Age, "Age 18 to 65 years");
        rule.polarity = Polarity::Exclusion;
        let rules = RuleSet {
            trial_nct: "NCT00000007".to_string(),
            criteria: vec![rule],
        };
        let outcome = evaluate_ruleset(&rules, &older_profile(), &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::LikelyIneligible);
        assert!(!outcome.suppressed_ineligible);
    }

    #[test]
    fn safety_gate_suppresses_a_low_confidence_age_exclusion() {
        let mut rule = criterion(CriterionKind::Age, "Age 18 to 65 years");
        rule.polarity = Polarity::Exclusion;
        rule.confidence = 0.5;
        let rules = RuleSet {
            trial_nct: "NCT00000008".to_string(),
            criteria: vec![rule],
        };
        let outcome = evaluate_ruleset(&rules, &older_profile(), &MatchConfig::default());
        assert_eq!(outcome.verdict, Verdict::PossiblyEligible);
        assert!(outcome.suppressed_ineligible);
    }

    #[test]
    fn biomarker_is_unknown_without_profile_information() {
        let mut rule = criterion(CriterionKind::Biomarker, "EGFR T790M mutation positive");
        rule.slots.biomarkers = vec!["EGFR T790M".to_string()];
        assert_eq!(
            evaluate_criterion(&rule, &profile()).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn biomarker_matches_a_profile_entry() {
        let mut rule = criterion(CriterionKind::Biomarker, "EGFR T790M mutation positive");
        rule.slots.biomarkers = vec!["EGFR T790M".to_string()];
        let carrier = PatientProfile {
            biomarkers: vec!["EGFR (T790M)".to_string()],
            ..profile()
        };
        assert_eq!(
            evaluate_criterion(&rule, &carrier).result,
            Evaluation::Satisfied
        );
    }

    fn biomarker_rule(slot: &str) -> Criterion {
        let mut rule = criterion(CriterionKind::Biomarker, slot);
        rule.slots.biomarkers = vec![slot.to_string()];
        rule
    }

    fn profile_with_biomarkers(entries: &[&str]) -> PatientProfile {
        PatientProfile {
            biomarkers: entries
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
            ..profile()
        }
    }

    #[test]
    fn biomarker_negative_slot_matches_negative_profile() {
        let rule = biomarker_rule("HER2 negative");
        let profile = profile_with_biomarkers(&["HER2 negative"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn biomarker_negative_slot_matches_wild_type_profile() {
        let rule = biomarker_rule("HER2 negative");
        let profile = profile_with_biomarkers(&["HER2 wild-type"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn biomarker_positive_slot_does_not_match_negative_profile() {
        let rule = biomarker_rule("HER2 positive");
        let profile = profile_with_biomarkers(&["HER2 negative"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn biomarker_positive_slot_matches_positive_profile() {
        let rule = biomarker_rule("HER2 positive");
        let profile = profile_with_biomarkers(&["HER2 positive"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn biomarker_negative_slot_does_not_match_positive_profile() {
        let rule = biomarker_rule("HER2 negative");
        let profile = profile_with_biomarkers(&["HER2 positive"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Unknown
        );
    }

    #[test]
    fn biomarker_wild_type_slot_requires_wild_type_profile() {
        let rule = biomarker_rule("KRAS wild-type");
        let mutated = profile_with_biomarkers(&["KRAS mutation"]);
        assert_eq!(
            evaluate_criterion(&rule, &mutated).result,
            Evaluation::Unknown
        );
        let wild_type = profile_with_biomarkers(&["KRAS wild-type"]);
        assert_eq!(
            evaluate_criterion(&rule, &wild_type).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn biomarker_no_match_is_unknown_not_violated() {
        let rule = biomarker_rule("EGFR T790M");
        let profile = profile_with_biomarkers(&["BRAF V600E"]);
        let result = evaluate_criterion(&rule, &profile).result;
        assert_eq!(result, Evaluation::Unknown);
        assert_ne!(result, Evaluation::Violated);
    }

    #[test]
    fn biomarker_partial_token_match_is_unknown() {
        let rule = biomarker_rule("EGFR T790M");
        let profile = profile_with_biomarkers(&["EGFR"]);
        assert_eq!(
            evaluate_criterion(&rule, &profile).result,
            Evaluation::Unknown
        );
    }

    // --- First cargo-mutants triage (run 53131349565) ---------------------
    // Tests below kill the 93 first-run survivors by function group, except
    // the eight equivalent mutants excluded in `.cargo/mutants.toml` (each
    // exclusion there states why no observable behaviour can differ).
    // Expectations follow docs/safety.md and the documented intent of each
    // helper; no production logic is changed by this triage.

    #[test]
    fn approved_wording_and_age_bounds_description_are_exact() {
        // Kills: may_be_eligible_wording -> "" / "xyzzy" (188:5) and
        // AgeBounds::describe -> "" / "xyzzy" (867:9). Loose `contains`
        // checks would let a replaced constant pass; assert equality.
        assert_eq!(may_be_eligible_wording(), MAY_BE_ELIGIBLE_WORDING);
        assert_eq!(
            may_be_eligible_wording(),
            "may be eligible based on the information provided"
        );
        assert_eq!(
            AgeBounds {
                min: Some(18),
                max: Some(75)
            }
            .describe(),
            "18 to 75 years"
        );
        assert_eq!(
            AgeBounds {
                min: Some(18),
                max: None
            }
            .describe(),
            "at least 18 years"
        );
        assert_eq!(
            AgeBounds {
                min: None,
                max: Some(75)
            }
            .describe(),
            "at most 75 years"
        );
        assert_eq!(AgeBounds::default().describe(), "no age bound");
    }

    #[test]
    fn approx_eq_uses_relative_tolerance_with_unit_floor() {
        // Kills: approx_eq -> false/true (709:5) and the operators at
        // 710:11 (-), 710:26 (<=) and 710:34 (*).
        assert!(approx_eq(1.0, 1.0), "equal values");
        assert!(approx_eq(5.0, 5.0), "equal non-zero values");
        assert!(!approx_eq(5.0, -5.0), "sign flip is not approximate");
        assert!(!approx_eq(1.0, 2.0), "far apart at unit scale");
        assert!(!approx_eq(1.0, 1.1), "far apart");
        assert!(approx_eq(1.0, 1.0 + 5e-10), "within 1e-9 of scale 1");
        assert!(!approx_eq(1.0, 1.0 + 2e-9), "outside 1e-9 of scale 1");
        assert!(approx_eq(0.0, 5e-10), "scale floor is 1.0 near zero");
        assert!(
            approx_eq(1_000_000_000.0, 1_000_000_000.5),
            "tolerance scales with magnitude"
        );
        assert!(
            !approx_eq(1_000_000_000.0, 1_000_000_002.0),
            "outside scaled tolerance"
        );
    }

    #[test]
    fn lab_comparators_are_exact_at_the_threshold() {
        // Kills: evaluate_lab_check 783:40 (< -> <=), 784:40 (<= -> >) and
        // 785:40 (> -> < / == / >=). The profile creatinine is 1.2 mg/dL, so
        // threshold 1.2 is the exact-equality boundary for every comparator.
        let cases = [
            (LabComparator::Lt, 1.2, Evaluation::Violated),
            (LabComparator::Lt, 1.5, Evaluation::Satisfied),
            (LabComparator::Lt, 1.0, Evaluation::Violated),
            (LabComparator::Le, 1.2, Evaluation::Satisfied),
            (LabComparator::Le, 1.0, Evaluation::Violated),
            (LabComparator::Le, 1.5, Evaluation::Satisfied),
            (LabComparator::Gt, 1.2, Evaluation::Violated),
            (LabComparator::Gt, 1.0, Evaluation::Satisfied),
            (LabComparator::Gt, 1.5, Evaluation::Violated),
            (LabComparator::Ge, 1.2, Evaluation::Satisfied),
            (LabComparator::Ge, 1.5, Evaluation::Violated),
            (LabComparator::Ge, 1.0, Evaluation::Satisfied),
            (LabComparator::Eq, 1.2, Evaluation::Satisfied),
            (LabComparator::Eq, 1.5, Evaluation::Violated),
        ];
        for (comparator, threshold, expected) in cases {
            let rule = lab_comparator_rule(comparator, threshold);
            assert_eq!(
                evaluate_criterion(&rule, &profile()).result,
                expected,
                "{comparator:?} {threshold}"
            );
        }
        // Near-equal Eq goes through approx_eq, not exact float equality.
        let near = lab_comparator_rule(LabComparator::Eq, 1.2 + 5e-10);
        assert_eq!(
            evaluate_criterion(&near, &profile()).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn negation_reason_prefix_tracks_the_flipped_outcome() {
        // Kills: apply_negation 423:29 (== -> !=). A flipped unknown must say
        // "still unknown"; a flipped decided outcome must name the
        // underlying check. Result-only assertions cannot see the swap.
        let mut rule = criterion(CriterionKind::Condition, "No history of asthma");
        rule.slots.conditions = vec!["asthma".to_string()];
        rule.slots.negated = true;

        let unknown = evaluate_criterion(&rule, &profile());
        assert_eq!(unknown.result, Evaluation::Unknown);
        assert!(
            unknown
                .reason
                .starts_with("negated criterion, still unknown"),
            "{}",
            unknown.reason
        );

        let asthmatic = PatientProfile {
            conditions: vec!["asthma".to_string()],
            ..profile()
        };
        let flipped = evaluate_criterion(&rule, &asthmatic);
        assert_eq!(flipped.result, Evaluation::Violated);
        assert!(
            flipped
                .reason
                .starts_with("negated criterion (underlying check Satisfied)"),
            "{}",
            flipped.reason
        );
        assert!(
            !flipped.reason.contains("still unknown"),
            "{}",
            flipped.reason
        );
    }

    #[test]
    fn partial_token_match_reason_distinguishes_sharing_from_no_match() {
        // Kills: shares_token -> false (469:5, partial collapses to "no
        // match") and shares_token -> true (469:5, "no match" collapses to
        // partial). Both paths are Unknown, so only the reason separates
        // them; assert it on the condition and biomarker paths.
        let mut lung = criterion(CriterionKind::Condition, "Diagnosis of lung cancer");
        lung.slots.conditions = vec!["lung cancer".to_string()];
        let partial_profile = PatientProfile {
            conditions: vec!["lung disease".to_string()],
            ..profile()
        };
        let partial = evaluate_criterion(&lung, &partial_profile);
        assert_eq!(partial.result, Evaluation::Unknown);
        assert!(
            partial.reason.contains("partial token match"),
            "{}",
            partial.reason
        );

        let mut asthma = criterion(CriterionKind::Condition, "Diagnosis of asthma");
        asthma.slots.conditions = vec!["asthma".to_string()];
        let no_match = evaluate_criterion(&asthma, &profile());
        assert_eq!(no_match.result, Evaluation::Unknown);
        assert!(
            no_match
                .reason
                .contains("no profile conditions entry matches"),
            "{}",
            no_match.reason
        );
        assert!(!no_match.reason.contains("partial"), "{}", no_match.reason);

        let biomarker_partial_rule = biomarker_rule("EGFR T790M");
        let partial_bio =
            evaluate_criterion(&biomarker_partial_rule, &profile_with_biomarkers(&["EGFR"]));
        assert!(
            partial_bio.reason.contains("partial token match"),
            "{}",
            partial_bio.reason
        );
        let none_bio = evaluate_criterion(
            &biomarker_partial_rule,
            &profile_with_biomarkers(&["BRAF V600E"]),
        );
        assert!(
            none_bio
                .reason
                .contains("no profile biomarkers entry matches"),
            "{}",
            none_bio.reason
        );
    }

    #[test]
    fn non_prefix_stays_attached_in_word_tokens_and_matching() {
        // Kills: word_tokens 449:26 (== -> != on `character == '-'`). With
        // the mutant, `non-small` tokenizes to `non` + `small`, so an
        // *inclusion* for small-cell disease would be satisfied by a
        // non-small-cell profile (the exclusion path is saved by the
        // less-specific guard, the inclusion path is not).
        assert_eq!(
            tokens_of("non-small cell lung cancer"),
            vec!["non-small", "cell", "lung", "cancer"]
        );
        let mut rule = criterion(
            CriterionKind::Condition,
            "Histologically confirmed small cell lung cancer",
        );
        rule.slots.conditions = vec!["small cell lung cancer".to_string()];
        let nsclc = PatientProfile {
            conditions: vec!["non-small cell lung cancer".to_string()],
            ..profile()
        };
        let result = evaluate_criterion(&rule, &nsclc);
        assert_eq!(result.result, Evaluation::Unknown);
        assert!(result.reason.contains("partial"), "{}", result.reason);
    }

    #[test]
    fn age_range_partner_boundaries_and_ordering_are_exact() {
        // Kills: age_range_partner 1028:14 (> -> == / >= on the first
        // number), 1039:19 (> -> == / >= on the second) and 1050:30
        // (<= -> > ordering). The ordering mutant is masked in
        // parse_age_bounds by the min/max swap, so assert the partner
        // directly; the 120 boundaries are observable either way.
        let ascending = lex("age 18 to 75 years");
        assert_eq!(age_range_partner(&ascending, 1), Some((3, 18, 75)));
        let descending = lex("age 75 to 18 years");
        assert_eq!(age_range_partner(&descending, 1), Some((3, 18, 75)));
        let first_120 = lex("age 120 to 120 years");
        assert_eq!(age_range_partner(&first_120, 1), Some((3, 120, 120)));
        let second_120 = lex("age 18 to 120 years");
        assert_eq!(age_range_partner(&second_120, 1), Some((3, 18, 120)));

        assert_eq!(
            parse_age_bounds("Age 120 to 120 years"),
            AgeBounds {
                min: Some(120),
                max: Some(120)
            }
        );
        assert_eq!(
            parse_age_bounds("Age 18 to 120 years"),
            AgeBounds {
                min: Some(18),
                max: Some(120)
            }
        );
    }

    #[test]
    fn parse_age_bounds_accepts_120_and_swaps_reversed_separate_bounds() {
        // Kills: parse_age_bounds 1137:18 (> -> == / >= skips the value
        // 120) and 1161:16 (> -> == leaves reversed separate bounds
        // unswapped). The > -> >= mutant at 1161 is equivalent (swapping
        // equal bounds is the identity) and is excluded in mutants.toml.
        assert_eq!(
            parse_age_bounds("Age 120 years or older"),
            AgeBounds {
                min: Some(120),
                max: None
            }
        );
        assert_eq!(
            parse_age_bounds("under 18 years, at least 75 years"),
            AgeBounds {
                min: Some(18),
                max: Some(75)
            }
        );
    }

    #[test]
    fn unanchored_numbers_do_not_become_age_bounds() {
        // Kills: is_year_unit -> true (911:5) via "18 to 75 dogs" (no year
        // unit after the partner), is_age_word -> true (915:5) via "score
        // 18 to 75 points" (no age word before, no year after), the whole
        // age_number_is_anchored -> true (1062:5), and its 1096:33
        // (&& -> ||) mutant via numbers with only an age-after word, only
        // a comparator-before, or only a bare year unit.
        assert_eq!(parse_age_bounds("18 to 75 dogs"), AgeBounds::default());
        assert_eq!(
            parse_age_bounds("score 18 to 75 points"),
            AgeBounds::default()
        );
        assert_eq!(parse_age_bounds("score 18 points"), AgeBounds::default());
        assert_eq!(parse_age_bounds("score 18 older"), AgeBounds::default());
        assert_eq!(parse_age_bounds("over 18 points"), AgeBounds::default());
        assert_eq!(
            parse_age_bounds("18 years scoring point"),
            AgeBounds::default()
        );
    }

    #[test]
    fn age_context_guards_use_the_documented_windows_and_words() {
        // Kills: age_context_allows 933:40 (== -> != on "consent"), 934:9
        // (&& -> || on the consent guard), 954:9 (&& -> || on the lab-unit
        // guard), 961:38 (+ -> * on the window end) and 1021:16
        // (&& -> || on soft-ban && malignancy).
        //
        // A guardian far outside the +-14 window and with no consent
        // anywhere does not ban the age bound (the consent guard needs
        // consent itself, and the hard-ban scan is window-local).
        let guardian_far = format!("guardian {}18 years or older", "alpha ".repeat(20));
        assert_eq!(
            parse_age_bounds(&guardian_far),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
        // Consent anywhere in the text does ban it (consent-clause ages
        // such as a jurisdiction's age of consent are not trial bounds).
        let consent_far = format!("consent {}18 years or older", "alpha ".repeat(20));
        assert_eq!(parse_age_bounds(&consent_far), AgeBounds::default());

        // "for patients" without any lab unit is ordinary age wording.
        assert_eq!(
            parse_age_bounds("for patients 18 years or older"),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
        // The lab qualifier the guard exists for stays banned.
        assert_eq!(
            parse_age_bounds("creatinine >= 50 ml/min for patients > 65 years"),
            AgeBounds::default()
        );

        // A hard-ban word more than 14 tokens after the number is outside
        // the window (index 10 here, so index * 14 would wrongly include
        // the distant "treatment").
        let distant_ban = format!(
            "{}18 years or older {}treatment",
            "alpha ".repeat(10),
            "alpha ".repeat(20)
        );
        assert_eq!(
            parse_age_bounds(&distant_ban),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );

        // Soft ban alone (prior/after, no malignancy word) and malignancy
        // alone do not ban; only the combination does.
        assert_eq!(
            parse_age_bounds("after prior screening 18 years or older"),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
        assert_eq!(
            parse_age_bounds("18 years or older with cancer history"),
            AgeBounds {
                min: Some(18),
                max: None
            }
        );
    }

    #[test]
    fn up_to_and_no_older_wordings_say_maximum() {
        // Kills: single_age_says_max 1108:9 (|| -> && before the "up to"
        // pair). Each text reaches "say max" through exactly one of the
        // two pair checks, with no max word around the number.
        assert_eq!(
            parse_age_bounds("up to 18 years of age"),
            AgeBounds {
                min: None,
                max: Some(18)
            }
        );
        assert_eq!(
            parse_age_bounds("no older than 18 years"),
            AgeBounds {
                min: None,
                max: Some(18)
            }
        );
    }

    #[test]
    fn evaluate_age_accepts_exactly_the_minimum_and_maximum() {
        // Kills: evaluate_age 1183:66 (< -> <=) and 1189:66 (> -> >=).
        // Bounds are inclusive (parse_age_bounds widens strict
        // comparators toward not excluding), so age == bound satisfies.
        let at_years = |years: u32| PatientProfile {
            age_days: Some(years * 365),
            ..profile()
        };
        let minimum = criterion(CriterionKind::Age, "18 years or older");
        assert_eq!(
            evaluate_criterion(&minimum, &at_years(18)).result,
            Evaluation::Satisfied
        );
        assert_eq!(
            evaluate_criterion(&minimum, &at_years(17)).result,
            Evaluation::Violated
        );
        let range = criterion(CriterionKind::Age, "Age 18 to 75 years");
        assert_eq!(
            evaluate_criterion(&range, &at_years(75)).result,
            Evaluation::Satisfied
        );
        assert_eq!(
            evaluate_criterion(&range, &at_years(76)).result,
            Evaluation::Violated
        );
        assert_eq!(
            evaluate_criterion(&range, &at_years(18)).result,
            Evaluation::Satisfied
        );
    }

    #[test]
    fn is_pregnancy_word_matches_only_pregnancy_stems() {
        // Kills: is_pregnancy_word -> true (1299:5). The public path also
        // separates them: a pregnancy-kind text with no pregnancy word is
        // "could not be extracted", not merely ambiguous.
        for word in [
            "pregnant",
            "pregnancy",
            "pregnancies",
            "non-pregnant",
            "nonpregnant",
        ] {
            assert!(is_pregnancy_word(word), "{word}");
        }
        for word in ["dog", "pre", "non", "negative", "test", "screening"] {
            assert!(!is_pregnancy_word(word), "{word}");
        }
        let rule = criterion(CriterionKind::Pregnancy, "Female participants only");
        let pregnant = PatientProfile {
            pregnant: Some(true),
            ..profile()
        };
        let result = evaluate_criterion(&rule, &pregnant);
        assert_eq!(result.result, Evaluation::Unknown);
        assert!(
            result.reason.contains("could not be extracted"),
            "{}",
            result.reason
        );
    }

    #[test]
    fn pregnancy_test_near_covers_only_the_documented_positions() {
        // Kills the pregnancy_test_near mutants at 1316:24 (+ -> * on
        // index+2), 1318:9 (|| -> && before index+3), 1319:24 (+ -> * on
        // index+3), 1324:14 (> -> <) and 1324:48 (- -> /) on the preceding
        // test word, and 1327:11 (> -> == / >=), 1327:31 (- -> /),
        // 1327:36 (== -> !=) and 1327:75 (- -> + / /) on "test for ...".
        // Two operators are only reachable through their guards in the
        // real code: at index 1 preceded by "for", > and >= differ in
        // whether tokens[index - 2] is evaluated at all.
        let cases: &[(&str, usize, bool)] = &[
            ("pregnancy test", 0, true),
            ("pregnancy screening", 0, true),
            ("pregnancy aa test", 0, true),
            ("pregnancy aa bb test", 0, true),
            ("pregnancy aa bb cc test", 0, false),
            ("aa pregnancy aa test", 1, true),
            ("aa pregnancy aa bb test", 1, true),
            ("aa bb pregnancy aa bb test", 2, true),
            ("aa bb pregnancy cc dd ee test", 2, false),
            ("test pregnancy", 1, true),
            ("aa test pregnancy", 2, true),
            ("test for pregnancy", 2, true),
            ("test aa pregnancy", 2, false),
            ("aa for pregnancy", 2, false),
            ("for pregnancy aa bb", 1, false),
            ("pregnancy aa", 0, false),
        ];
        for (text, index, expected) in cases {
            assert_eq!(
                pregnancy_test_near(&tokens_of(text), *index),
                *expected,
                "{text} at {index}"
            );
        }
    }

    #[test]
    fn positive_pregnancy_test_status_tracks_positive_wording() {
        // Kills: positive_test_status 1342:12 (delete !), 1342:38
        // (|| -> &&) and 1346:26 (+ -> * on the window end). The "positive
        // result on the pregnancy test" wording puts the pregnancy word
        // outside the deleted-! skip and the positive word at its own
        // index outside test-nearness, so only the pregnancy scan sees it.
        assert_eq!(
            positive_test_status(&tokens_of("pregnancy test positive")),
            (false, true)
        );
        assert_eq!(
            positive_test_status(&tokens_of("positive result on the pregnancy test")),
            (false, true)
        );
        assert_eq!(
            positive_test_status(&tokens_of("positive pregnancy result declared")),
            (false, false)
        );
        assert_eq!(
            positive_test_status(&tokens_of("must not have a positive pregnancy test")),
            (true, false)
        );
        assert_eq!(
            positive_test_status(&tokens_of("negative pregnancy test")),
            (false, false)
        );
        assert_pregnancy_outcomes(
            "Positive result on the pregnancy test",
            Evaluation::Violated,
            Evaluation::Satisfied,
        );
        // Delete-! geometry: the test word precedes "pregnancy", the two
        // following words are near no test word, and "positive" is only
        // inside the pregnancy token's window (not any other token's
        // test-near window processed under the mutant).
        assert_eq!(
            positive_test_status(&tokens_of("test pregnancy outcome documented positive")),
            (false, true)
        );
        assert_pregnancy_outcomes(
            "test pregnancy outcome documented positive",
            Evaluation::Violated,
            Evaluation::Satisfied,
        );
        assert_pregnancy_outcomes(
            "pregnancy test positive",
            Evaluation::Violated,
            Evaluation::Satisfied,
        );
        assert_pregnancy_outcomes(
            "positive pregnancy result declared",
            Evaluation::Unknown,
            Evaluation::Unknown,
        );
    }

    #[test]
    fn has_negative_pregnancy_test_covers_its_three_phrasings() {
        // Kills: has_negative_pregnancy_test 1375:49 (&& -> ||), 1375:86
        // and 1375:90 (+ -> * on the candidate index), 1379:33 (+ -> * /
        // -), 1379:62 (== -> !=) and 1381:32 (+ -> * / -) on "negative
        // for ...", 1380:17 (&& -> ||) on that branch, and 1387:37
        // (&& -> ||) on the trailing-negative branch. The 1389:29 slice
        // start mutant is equivalent (the added token is the pregnancy
        // word itself, never "negative") and is excluded in mutants.toml.
        // The public path cannot separate several of these (negative
        // status wording reports the same NotPregnant outcome), so the
        // helper that owns the phrasing is asserted directly.
        let cases: &[(&str, bool)] = &[
            ("negative pregnancy test", true),
            ("negative pregnancy foo bar test", true),
            ("negative test pregnancy", true),
            ("negative for pregnancy", true),
            ("aa bb negative for pregnancy", true),
            ("pregnancy test foo negative", true),
            ("negative pregnancy result", false),
            ("negative foo test", false),
            ("negative for result", false),
            ("negative xyz pregnancy", false),
            ("aa test bb negative", false),
            ("pregnancy foo negative", false),
        ];
        for (text, expected) in cases {
            assert_eq!(
                has_negative_pregnancy_test(&tokens_of(text), false),
                *expected,
                "{text}"
            );
        }
        // A negated positive test is a negative test by definition.
        assert!(has_negative_pregnancy_test(
            &tokens_of("must not have a positive pregnancy test"),
            true
        ));
    }

    #[test]
    fn no_clinical_pregnancy_is_a_negative_status_requirement() {
        // Kills: has_negative_pregnancy_status 1443:18 (== -> != on
        // `token == "pregnancy"`). "No clinical pregnancy" reaches
        // NotPregnant only through the noun-negation branch for the
        // token "pregnancy" (marker "no", filler "clinical"); with !=
        // that branch is disabled for "pregnancy" itself.
        assert!(has_negative_pregnancy_status(&tokens_of(
            "no clinical pregnancy"
        )));
        assert!(has_negative_pregnancy_status(&tokens_of(
            "no evidence of pregnancy"
        )));
        assert_pregnancy_outcomes(
            "No clinical pregnancy",
            Evaluation::Satisfied,
            Evaluation::Violated,
        );
    }

    #[test]
    fn pregnancy_plans_are_unverifiable_actions() {
        // Kills: has_pregnancy_plan -> false (1458:5) and 1463:26
        // (+ -> * on the window end, which at plan index 0 empties the
        // window). Publicly this is the unverifiable reason, not the
        // ambiguous one; both profiles stay Unknown either way.
        assert!(has_pregnancy_plan(&tokens_of("plan pregnancy")));
        assert!(has_pregnancy_plan(&tokens_of("plans to become pregnant")));
        assert!(has_pregnancy_plan(&tokens_of("aa plan pregnancy")));
        assert!(!has_pregnancy_plan(&tokens_of(
            "plan aa bb cc dd pregnancy"
        )));
        assert_pregnancy_reason("plan pregnancy", "action or commitment");
        assert_pregnancy_reason("No plans to become pregnant", "action or commitment");
    }

    #[test]
    fn pregnancy_guidance_needs_counsel_or_report_to_a_clinician() {
        // Kills: has_pregnancy_guidance 1477:51 (|| -> && between the
        // counsel and precaution prefixes — one token cannot start with
        // both) and 1487:24 (&& -> || between report and clinician).
        // Counsel/precaution are asserted directly: through the public
        // path the counselling token also trips the separate
        // has_unverifiable any() scan, which masks the guidance mutant.
        assert!(has_pregnancy_guidance(&tokens_of("counsel pregnancy")));
        assert!(has_pregnancy_guidance(&tokens_of("pregnancy precautions")));
        assert!(!has_pregnancy_guidance(&tokens_of("report pregnancy")));
        assert!(!has_pregnancy_guidance(&tokens_of("physician pregnancy")));
        assert!(has_pregnancy_guidance(&tokens_of(
            "report pregnancy to physician"
        )));
        assert!(!has_pregnancy_guidance(&tokens_of("pregnancy")));
        // Report alone (no clinician) must not become unverifiable.
        assert_pregnancy_reason(
            "Please report pregnancy",
            "unambiguous pregnancy requirement",
        );
    }

    #[test]
    fn unverifiable_pregnancy_actions_are_reported_as_such() {
        // Kills: has_unverifiable_pregnancy_action 1492:9 (|| -> && on
        // contraception), 1495:13 (|| -> && before "avoid"), 1498:8
        // (|| -> && before contraception) and 1499:9 (|| -> && before
        // has_pregnancy_plan). Each text trips exactly one unverifiable
        // branch, so the mutant falls through to Ambiguous — same Unknown
        // result, different reason. The 1496:13 / 1497:13 counsel and
        // precaution connectors are equivalent (has_pregnancy_guidance
        // independently covers both prefixes in this same function) and
        // are excluded in mutants.toml.
        for text in [
            "birth control and pregnancy",
            "contraception and pregnancy",
            "avoid pregnancy",
            "prevent pregnancy",
            "plans to become pregnant",
        ] {
            assert_pregnancy_reason(text, "action or commitment");
        }
    }

    #[test]
    fn positive_pregnancy_status_covers_its_documented_wordings() {
        // Kills: has_positive_pregnancy_status 1519:17 (&& -> || on
        // "pregnancy is required/confirmed"), 1526:33 (- -> /) and
        // 1526:38 (== -> !=) on "weeks of pregnancy", 1535:28 (+ -> * on
        // the at/between lookahead), 1537:17 (&& -> ||), 1537:33 (+ -> -)
        // and 1537:45 (+ -> * / -) on the digit scan. The 1537:33
        // + -> * mutant is equivalent (the slice then starts at the
        // literal token "pregnancy", which is never all digits) and is
        // excluded in mutants.toml.
        let cases: &[(&str, bool)] = &[
            ("pregnancy is required", true),
            ("pregnancy is xyz", false),
            ("pregnancy xyz required", false),
            ("12 weeks of pregnancy", true),
            ("weeks xyz pregnancy", false),
            ("pregnancy at 12 weeks", true),
            ("aa pregnancy at foo 12", true),
            ("pregnancy at xyz", false),
            ("pregnancy foo 12", false),
            ("12 pregnancy at xyz", false),
        ];
        for (text, expected) in cases {
            assert_eq!(
                has_positive_pregnancy_status(&tokens_of(text)),
                *expected,
                "{text}"
            );
        }
        assert_pregnancy_outcomes(
            "12 weeks of pregnancy",
            Evaluation::Violated,
            Evaluation::Satisfied,
        );
        assert_pregnancy_outcomes(
            "pregnancy at 12 weeks",
            Evaluation::Violated,
            Evaluation::Satisfied,
        );
        assert_pregnancy_outcomes("pregnancy is xyz", Evaluation::Unknown, Evaluation::Unknown);
    }

    #[test]
    fn ecog_lower_bounds_are_not_upper_bounds() {
        // Kills: parse_ecog_max 1621:54 (== -> != on "ecog"), 1629:62
        // (|| -> && between the >= and > symbols) and 1630:9 (|| -> && on
        // "at least"). The 1622:32 window-start mutant is equivalent
        // (the slice then starts at the literal "ecog" token, which is
        // no number, symbol or "at least" pair) and is excluded in
        // mutants.toml. The leading fillers put the real "ecog" beyond
        // the mutant's shifted window.
        let distant = format!("{}ECOG 2", "alpha ".repeat(8));
        assert_eq!(parse_ecog_max(&lex(&distant)), Some(2));
        assert_eq!(parse_ecog_max(&lex("ECOG 0-1")), Some(1));
        assert_eq!(parse_ecog_max(&lex("ECOG \u{2265} 2")), None);
        assert_eq!(parse_ecog_max(&lex("ECOG > 1")), None);
        assert_eq!(parse_ecog_max(&lex("ECOG at least 2")), None);

        let distant_rule = criterion(CriterionKind::PerformanceStatus, &distant);
        assert_eq!(
            evaluate_criterion(&distant_rule, &profile()).result,
            Evaluation::Satisfied
        );
        let lower_bound = criterion(CriterionKind::PerformanceStatus, "ECOG \u{2265} 2");
        assert_eq!(
            evaluate_criterion(&lower_bound, &profile()).result,
            Evaluation::Unknown
        );
    }
}
