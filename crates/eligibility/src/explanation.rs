//! Per-criterion explanations for a trial match.
//!
//! An explanation lists every criterion with its evaluation, confidence,
//! reason and the profile field that was used, and repeats the unknown
//! criteria in their own group (PRD sections 7.6 and 7.7,
//! `docs/safety.md` section 2).

use std::collections::BTreeMap;
use std::fmt;

use crate::criterion::CriterionKind;
use crate::matcher::{Evaluation, MAY_BE_ELIGIBLE_WORDING, TrialMatch, Verdict};

/// One criterion's contribution to a trial match.
#[derive(Debug, Clone, PartialEq)]
pub struct CriterionEvaluation {
    /// Identifier of the criterion within the rule set.
    pub criterion_id: u32,
    /// Criterion kind.
    pub kind: CriterionKind,
    /// Three-valued evaluation.
    pub result: Evaluation,
    /// Parser confidence of the criterion, in `0.0..=1.0`.
    pub confidence: f32,
    /// Why the criterion evaluated the way it did.
    pub reason: String,
    /// Profile field that was used, when one was.
    pub profile_field: Option<String>,
}

/// Unknown criteria of one kind, grouped for the explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownGroup {
    /// Criterion kind shared by the group.
    pub kind: CriterionKind,
    /// Identifiers of the unknown criteria of this kind, in input order.
    pub criterion_ids: Vec<u32>,
}

/// Rendered explanation of one trial match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    /// One-line verdict summary.
    pub verdict_line: String,
    /// One rendered line per criterion, in input order.
    pub criterion_lines: Vec<String>,
    /// Unknown criteria grouped by kind.
    pub unknown_groups: Vec<UnknownGroup>,
}

impl Explanation {
    /// Renders the verdict line, the criterion lines and the unknown groups.
    #[must_use]
    pub fn render(&self) -> String {
        let mut lines = vec![self.verdict_line.clone()];
        lines.extend(self.criterion_lines.iter().map(|line| format!("  {line}")));
        for group in &self.unknown_groups {
            let kind = group.kind;
            let ids = group
                .criterion_ids
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("  unknown [{kind:?}]: {ids}"));
        }
        lines.join("\n")
    }
}

impl fmt::Display for Explanation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render())
    }
}

/// Builds the explanation for a trial match.
///
/// The verdict line keeps the uncertainty: positive verdicts carry
/// [`MAY_BE_ELIGIBLE_WORDING`], and the ineligible line says the verdict is
/// based on the information provided.
#[must_use]
pub fn explain(trial: &TrialMatch) -> Explanation {
    let verdict = trial.verdict;
    let label = verdict.label();
    let violated = trial.violated_count;
    let unknown = trial.unknown_count;
    let sentence = MAY_BE_ELIGIBLE_WORDING;
    let verdict_line = if verdict == Verdict::LikelyIneligible {
        format!(
            "{label} based on the information provided ({violated} violated, {unknown} unknown)"
        )
    } else if trial.suppressed_ineligible {
        format!(
            "{sentence} ({label}: exclusion suppressed because no confident age, sex, pregnancy or lab-value violation was present; {violated} violated, {unknown} unknown)"
        )
    } else {
        format!("{sentence} ({label}: {violated} violated, {unknown} unknown)")
    };

    let mut groups: BTreeMap<CriterionKind, Vec<u32>> = BTreeMap::new();
    let mut criterion_lines = Vec::with_capacity(trial.reasons.len());
    for evaluation in &trial.reasons {
        let id = evaluation.criterion_id;
        let kind = evaluation.kind;
        let result = evaluation.result;
        let confidence = evaluation.confidence;
        let field = evaluation.profile_field.as_deref().unwrap_or("none");
        let reason = &evaluation.reason;
        criterion_lines.push(format!(
            "#{id} [{kind:?}] {result:?} (confidence {confidence:.2}, profile field {field}): {reason}"
        ));
        if result == Evaluation::Unknown {
            groups.entry(kind).or_default().push(id);
        }
    }
    let unknown_groups = groups
        .into_iter()
        .map(|(kind, criterion_ids)| UnknownGroup {
            kind,
            criterion_ids,
        })
        .collect();

    Explanation {
        verdict_line,
        criterion_lines,
        unknown_groups,
    }
}

#[cfg(test)]
mod tests {
    use super::{CriterionEvaluation, explain};
    use crate::criterion::{Criterion, CriterionKind, Polarity, RuleSet};
    use crate::matcher::{Evaluation, MatchConfig, evaluate_ruleset};
    use crate::profile::PatientProfile;

    fn ruleset() -> RuleSet {
        let mut matched = Criterion::new(
            1,
            Polarity::Inclusion,
            CriterionKind::Condition,
            "Diagnosis of diabetes",
        );
        matched.slots.conditions = vec!["diabetes".to_string()];
        RuleSet {
            trial_nct: "NCT00000005".to_string(),
            criteria: vec![
                matched,
                Criterion::new(2, Polarity::Inclusion, CriterionKind::Stage, "Stage II"),
                Criterion::new(3, Polarity::Inclusion, CriterionKind::Stage, "Stage III"),
            ],
        }
    }

    fn profile() -> PatientProfile {
        PatientProfile {
            age_days: Some(40 * 365),
            conditions: vec!["diabetes".to_string()],
            ..PatientProfile::default()
        }
    }

    #[test]
    fn explanation_lists_each_criterion_and_groups_unknowns() {
        let trial = evaluate_ruleset(&ruleset(), &profile(), &MatchConfig::default());
        let explanation = explain(&trial);
        assert_eq!(explanation.criterion_lines.len(), 3);
        assert_eq!(explanation.unknown_groups.len(), 1);
        assert_eq!(explanation.unknown_groups[0].kind, CriterionKind::Stage);
        assert_eq!(explanation.unknown_groups[0].criterion_ids, vec![2, 3]);

        let rendered = explanation.render();
        assert!(rendered.contains("#1 [Condition] Satisfied"));
        assert!(rendered.contains("unknown [Stage]: 2, 3"));
        assert!(rendered.contains("may be eligible based on the information provided"));
        assert_eq!(explanation.to_string(), rendered);
    }

    #[test]
    fn ineligible_explanation_does_not_use_the_affirmative_sentence() {
        let mut rules = ruleset();
        rules.criteria.push(Criterion {
            id: 4,
            polarity: Polarity::Exclusion,
            slots: crate::criterion::Slots::default(),
            ..Criterion::new(
                4,
                Polarity::Exclusion,
                CriterionKind::Age,
                "Age 18 to 65 years",
            )
        });
        let trial = evaluate_ruleset(&rules, &profile(), &MatchConfig::default());
        let rendered = explain(&trial).render();
        assert!(rendered.contains("likely ineligible based on the information provided"));
        assert!(!rendered.contains("may be eligible"));
    }

    #[test]
    fn criterion_evaluation_carries_the_profile_field() {
        let evaluation = CriterionEvaluation {
            criterion_id: 9,
            kind: CriterionKind::Age,
            result: Evaluation::Unknown,
            confidence: 0.5,
            reason: "the profile does not provide an age".to_string(),
            profile_field: Some("age_days".to_string()),
        };
        assert_eq!(evaluation.profile_field.as_deref(), Some("age_days"));
    }
}
