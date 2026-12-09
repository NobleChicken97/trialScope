//! Metamorphic and false-exclusion-bias properties of the matcher.
//!
//! Metamorphic properties: reordering criteria and adding an irrelevant
//! satisfied inclusion must not change the verdict. Safety property: unknown
//! criteria alone must never produce a likely-ineligible verdict.

use browspriv_eligibility::{
    Criterion, CriterionKind, MatchConfig, PatientProfile, Polarity, RuleSet, Sex, Verdict,
    evaluate_ruleset,
};

fn profile() -> PatientProfile {
    PatientProfile {
        age_days: Some(40 * 365),
        sex: Some(Sex::Female),
        conditions: vec!["hypertension".to_string()],
        ..PatientProfile::default()
    }
}

fn trial(criteria: Vec<Criterion>) -> RuleSet {
    RuleSet {
        trial_nct: "NCT00000009".to_string(),
        criteria,
    }
}

fn inclusion(id: u32, kind: CriterionKind, text: &str) -> Criterion {
    Criterion::new(id, Polarity::Inclusion, kind, text)
}

fn satisfied_condition(id: u32, condition: &str) -> Criterion {
    let mut criterion = inclusion(id, CriterionKind::Condition, condition);
    criterion.slots.conditions = vec![condition.to_string()];
    criterion
}

#[test]
fn reordering_criteria_does_not_change_the_verdict() {
    let age = inclusion(1, CriterionKind::Age, "18 years or older");
    let stage = inclusion(2, CriterionKind::Stage, "Stage II");
    let sex = inclusion(3, CriterionKind::Sex, "Female");
    let config = MatchConfig::default();

    let forward = evaluate_ruleset(
        &trial(vec![age.clone(), stage.clone(), sex.clone()]),
        &profile(),
        &config,
    );
    let reversed = evaluate_ruleset(&trial(vec![sex, stage, age]), &profile(), &config);

    assert_eq!(forward.verdict, reversed.verdict);
    assert_eq!(forward.unknown_count, reversed.unknown_count);
    assert_eq!(forward.violated_count, reversed.violated_count);
}

#[test]
fn adding_an_irrelevant_satisfied_inclusion_does_not_change_the_verdict() {
    let config = MatchConfig::default();

    // Many unknowns: possibly eligible.
    let mut criteria = vec![
        inclusion(1, CriterionKind::Stage, "Stage II"),
        inclusion(2, CriterionKind::Stage, "Stage III"),
        inclusion(3, CriterionKind::Stage, "Stage IV"),
    ];
    let before = evaluate_ruleset(&trial(criteria.clone()), &profile(), &config);
    assert_eq!(before.verdict, Verdict::PossiblyEligible);
    criteria.push(satisfied_condition(4, "hypertension"));
    let after = evaluate_ruleset(&trial(criteria), &profile(), &config);
    assert_eq!(before.verdict, after.verdict);
    assert_eq!(before.unknown_count, after.unknown_count);
    assert_eq!(before.violated_count, after.violated_count);

    // Few unknowns: likely eligible.
    let mut criteria = vec![inclusion(1, CriterionKind::Stage, "Stage II")];
    let before = evaluate_ruleset(&trial(criteria.clone()), &profile(), &config);
    assert_eq!(before.verdict, Verdict::LikelyEligible);
    criteria.push(satisfied_condition(2, "hypertension"));
    let after = evaluate_ruleset(&trial(criteria), &profile(), &config);
    assert_eq!(before.verdict, after.verdict);
}

#[test]
fn unknown_heavy_rulesets_prefer_possibly_eligible_over_likely_ineligible() {
    let criteria: Vec<Criterion> = (0..8)
        .map(|id| inclusion(id, CriterionKind::Procedure, "Prior surgery"))
        .collect();
    let outcome = evaluate_ruleset(&trial(criteria), &profile(), &MatchConfig::default());
    assert_eq!(outcome.verdict, Verdict::PossiblyEligible);
    assert_eq!(outcome.unknown_count, 8);
    assert_eq!(outcome.violated_count, 0);
}

#[test]
fn unknowns_alone_never_produce_likely_ineligible() {
    let criteria: Vec<Criterion> = (0..6)
        .map(|id| inclusion(id, CriterionKind::Lifestyle, "Never smoker"))
        .collect();
    let rules = trial(criteria);
    for max_unknown in 0..=10 {
        let config = MatchConfig {
            max_unknown_for_likely: max_unknown,
            ..MatchConfig::default()
        };
        let outcome = evaluate_ruleset(&rules, &profile(), &config);
        assert_ne!(
            outcome.verdict,
            Verdict::LikelyIneligible,
            "max_unknown = {max_unknown}"
        );
    }
}

#[test]
fn unknown_exclusions_do_not_exclude() {
    let mut exclusion = Criterion::new(
        1,
        Polarity::Exclusion,
        CriterionKind::Condition,
        "History of liver disease",
    );
    exclusion.slots.conditions = vec!["liver disease".to_string()];
    let outcome = evaluate_ruleset(&trial(vec![exclusion]), &profile(), &MatchConfig::default());
    assert_eq!(outcome.verdict, Verdict::LikelyEligible);
    assert_eq!(outcome.unknown_count, 1);
    assert_eq!(outcome.violated_count, 0);
}
