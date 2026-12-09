//! Randomized property tests of the matcher's conservative verdict logic.
//!
//! Properties:
//! - a criterion that evaluates to satisfied keeps its evaluation, and the
//!   verdict cannot get worse, when an unrelated satisfied inclusion is added;
//! - an empty profile never yields a likely-ineligible verdict without an
//!   explicit violation;
//! - reordering criteria preserves the verdict and the counts.
//!
//! The generator is a std-only LCG (the MMIX constants the other crate fuzz
//! loops use), so every run replays exactly.

use browspriv_eligibility::{
    Criterion, CriterionKind, Evaluation, LabCheck, LabComparator, MatchConfig, PatientProfile,
    Polarity, RuleSet, Sex, Verdict, evaluate_criterion, evaluate_ruleset,
};

/// Deterministic pseudo-random generator (64-bit LCG, MMIX constants).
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

/// Ordering rank of a verdict: higher is better.
fn rank(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::LikelyIneligible => 0,
        Verdict::PossiblyEligible => 1,
        Verdict::LikelyEligible => 2,
    }
}

fn trial(criteria: Vec<Criterion>) -> RuleSet {
    RuleSet {
        trial_nct: "NCT00000001".to_string(),
        criteria,
    }
}

const CONDITIONS: [&str; 4] = ["breast cancer", "type 2 diabetes", "asthma", "hypertension"];
const MEDICATIONS: [&str; 3] = ["metformin", "tamoxifen", "placebo"];

/// Random small profile covering every field the matcher reads.
fn random_profile(rng: &mut Lcg) -> PatientProfile {
    PatientProfile {
        age_days: match rng.below(4) {
            0 => None,
            _ => Some(u32::try_from(18 + rng.below(70)).expect("age fits u32") * 365),
        },
        sex: match rng.below(4) {
            0 => None,
            1 => Some(Sex::Female),
            2 => Some(Sex::Male),
            _ => Some(Sex::Other),
        },
        conditions: (0..rng.below(3))
            .map(|_| CONDITIONS[rng.below(CONDITIONS.len())].to_string())
            .collect(),
        medications: (0..rng.below(3))
            .map(|_| MEDICATIONS[rng.below(MEDICATIONS.len())].to_string())
            .collect(),
        biomarkers: Vec::new(),
        labs: if rng.below(2) == 0 {
            Vec::new()
        } else {
            vec![browspriv_eligibility::LabValue {
                name: "creatinine".to_string(),
                value: f64::from(u32::try_from(rng.below(200)).expect("fits")) / 100.0,
                unit: "mg/dL".to_string(),
            }]
        },
        performance_status: match rng.below(4) {
            0 => None,
            n => Some(u8::try_from(n - 1).expect("fits u8")),
        },
        pregnant: match rng.below(3) {
            0 => None,
            1 => Some(true),
            _ => Some(false),
        },
        notes: String::new(),
    }
}

/// Random criterion over a kind the matcher evaluates automatically.
fn random_criterion(rng: &mut Lcg, id: u32) -> Criterion {
    let polarity = if rng.below(4) == 0 {
        Polarity::Exclusion
    } else {
        Polarity::Inclusion
    };
    match rng.below(6) {
        0 => {
            const TEXTS: [&str; 4] = [
                "18 years or older",
                "65 years or younger",
                "between 18 and 75 years",
                "age 40",
            ];
            Criterion::new(
                id,
                polarity,
                CriterionKind::Age,
                TEXTS[rng.below(TEXTS.len())],
            )
        }
        1 => {
            const TEXTS: [&str; 3] = ["female participants", "male participants", "men and women"];
            Criterion::new(
                id,
                polarity,
                CriterionKind::Sex,
                TEXTS[rng.below(TEXTS.len())],
            )
        }
        2 => {
            let mut criterion = Criterion::new(id, polarity, CriterionKind::Condition, "diagnosis");
            criterion.slots.conditions = vec![CONDITIONS[rng.below(CONDITIONS.len())].to_string()];
            criterion
        }
        3 => {
            let mut criterion = Criterion::new(
                id,
                polarity,
                CriterionKind::Medication,
                "current medication",
            );
            criterion.slots.drugs = vec![MEDICATIONS[rng.below(MEDICATIONS.len())].to_string()];
            criterion
        }
        4 => {
            const COMPARATORS: [LabComparator; 5] = [
                LabComparator::Lt,
                LabComparator::Le,
                LabComparator::Gt,
                LabComparator::Ge,
                LabComparator::Eq,
            ];
            let mut criterion =
                Criterion::new(id, polarity, CriterionKind::LabValue, "creatinine check");
            criterion.slots.lab = Some(LabCheck {
                name: "creatinine".to_string(),
                comparator: COMPARATORS[rng.below(COMPARATORS.len())],
                threshold: f64::from(u32::try_from(rng.below(250)).expect("fits")) / 100.0,
                unit: "mg/dL".to_string(),
            });
            criterion
        }
        _ => {
            const TEXTS: [&str; 2] = ["pregnant", "not pregnant"];
            Criterion::new(
                id,
                polarity,
                CriterionKind::Pregnancy,
                TEXTS[rng.below(TEXTS.len())],
            )
        }
    }
}

/// Adding a satisfied inclusion must neither change a satisfied criterion's
/// evaluation nor worsen the verdict.
#[test]
fn satisfied_criteria_survive_an_unrelated_satisfied_inclusion() {
    let mut rng = Lcg::new(0x5EED_C0DE_2026);
    let mut checked = 0_usize;
    for case in 0..500 {
        let profile = random_profile(&mut rng);
        let config = MatchConfig {
            max_unknown_for_likely: rng.below(4),
            ..MatchConfig::default()
        };
        let mut criteria: Vec<Criterion> = (0..=rng.below(4))
            .map(|id| random_criterion(&mut rng, u32::try_from(id).expect("fits")))
            .collect();
        let before = evaluate_ruleset(&trial(criteria.clone()), &profile, &config);
        let Some(position) = before
            .reasons
            .iter()
            .position(|reason| reason.result == Evaluation::Satisfied)
        else {
            continue;
        };
        // Find a new inclusion that this profile also satisfies.
        let Some(extra) = (0..20).find_map(|_| {
            let id = u32::try_from(criteria.len()).expect("fits");
            let mut candidate = random_criterion(&mut rng, id);
            candidate.polarity = Polarity::Inclusion;
            (evaluate_criterion(&candidate, &profile).result == Evaluation::Satisfied)
                .then_some(candidate)
        }) else {
            continue;
        };
        criteria.push(extra);
        let after = evaluate_ruleset(&trial(criteria), &profile, &config);
        assert_eq!(
            after.reasons[position], before.reasons[position],
            "case {case}: a satisfied criterion changed evaluation"
        );
        assert!(
            rank(after.verdict) >= rank(before.verdict),
            "case {case}: verdict got worse, {:?} -> {:?}",
            before.verdict,
            after.verdict
        );
        checked += 1;
    }
    assert!(
        checked > 100,
        "only {checked} cases had a satisfied criterion plus a satisfied inclusion"
    );
}

/// An empty profile carries no violating evidence, so it can never be judged
/// likely ineligible without an explicit violation counted by the matcher.
#[test]
fn empty_profile_never_likely_ineligible_without_a_violation() {
    let mut rng = Lcg::new(0x5EED_E11E_2026);
    for case in 0..500 {
        let config = MatchConfig {
            max_unknown_for_likely: rng.below(4),
            ..MatchConfig::default()
        };
        let criteria: Vec<Criterion> = (0..=rng.below(6))
            .map(|id| random_criterion(&mut rng, u32::try_from(id).expect("fits")))
            .collect();
        let outcome = evaluate_ruleset(&trial(criteria), &PatientProfile::default(), &config);
        if outcome.verdict == Verdict::LikelyIneligible {
            assert!(
                outcome.violated_count > 0,
                "case {case}: likely ineligible without an explicit violation"
            );
        }
        assert!(
            outcome.violated_count > 0 || outcome.verdict != Verdict::LikelyIneligible,
            "case {case}: no violation but likely ineligible"
        );
    }
}

/// The verdict and the counts are order-independent.
#[test]
fn reordering_criteria_preserves_verdict_and_counts() {
    let mut rng = Lcg::new(0x5EED_0DDE_2026);
    for case in 0..300 {
        let profile = random_profile(&mut rng);
        let config = MatchConfig {
            max_unknown_for_likely: rng.below(4),
            ..MatchConfig::default()
        };
        let mut criteria: Vec<Criterion> = (0..=rng.below(6))
            .map(|id| random_criterion(&mut rng, u32::try_from(id).expect("fits")))
            .collect();
        let forward = evaluate_ruleset(&trial(criteria.clone()), &profile, &config);
        criteria.reverse();
        let reversed = evaluate_ruleset(&trial(criteria), &profile, &config);
        assert_eq!(forward.verdict, reversed.verdict, "case {case}: verdict");
        assert_eq!(
            forward.unknown_count, reversed.unknown_count,
            "case {case}: unknown count"
        );
        assert_eq!(
            forward.violated_count, reversed.violated_count,
            "case {case}: violated count"
        );
    }
}
