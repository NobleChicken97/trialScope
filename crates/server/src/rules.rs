//! Parsed eligibility rules: loading `rules.jsonl.zst` into memory.
//!
//! The offline parser writes one JSON object per trial in the shape of the
//! eligibility crate's [`RuleSet`]. This module keeps local serde mirrors of
//! that on-disk shape - the eligibility crate owns no serialization - and
//! converts every line into the crate's types at startup (PRD section 7.6).

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use browspriv_eligibility::{
    Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet, Slots,
};
use serde::Deserialize;

/// Rules file name inside the rules directory.
pub const RULES_FILE: &str = "rules.jsonl.zst";

/// One trial's rules as written by the offline parser.
#[derive(Debug, Deserialize)]
struct RawRuleSet {
    /// Trial registry identifier.
    trial_nct: String,
    /// Criteria in source order.
    #[serde(default)]
    criteria: Vec<RawCriterion>,
}

/// One criterion as written by the offline parser.
#[derive(Debug, Deserialize)]
struct RawCriterion {
    /// Identifier unique within the trial's rule set.
    id: u32,
    /// Inclusion or exclusion.
    polarity: RawPolarity,
    /// Classified criterion type.
    kind: RawKind,
    /// Extracted structured slots.
    #[serde(default)]
    slots: RawSlots,
    /// Parser confidence in `0.0..=1.0`.
    #[serde(default = "full_confidence")]
    confidence: f32,
    /// Byte span of the original text, `(start, end)`.
    #[serde(default)]
    span: (u32, u32),
    /// Original criterion text.
    #[serde(default)]
    text: String,
}

/// Structured slots as written by the offline parser.
#[derive(Debug, Default, Deserialize)]
struct RawSlots {
    /// Conditions mentioned by the criterion.
    #[serde(default)]
    conditions: Vec<String>,
    /// Drugs mentioned by the criterion.
    #[serde(default)]
    drugs: Vec<String>,
    /// Genes, variants or other biomarkers mentioned by the criterion.
    #[serde(default)]
    biomarkers: Vec<String>,
    /// First laboratory check, when one was extracted.
    #[serde(default)]
    lab: Option<RawLab>,
    /// Every laboratory check, when the parser extracted more than one.
    ///
    /// Defaulted so rule files written before multi-lab support still load.
    #[serde(default)]
    labs: Vec<RawLab>,
    /// Time window as written.
    #[serde(default)]
    time_window: Option<String>,
    /// Whether the criterion text negates the extracted concepts.
    #[serde(default)]
    negated: bool,
}

/// A laboratory check as written by the offline parser.
#[derive(Debug, Deserialize)]
struct RawLab {
    /// Analyte name.
    name: String,
    /// Comparison operator as a math symbol.
    comparator: RawComparator,
    /// Numeric threshold.
    threshold: f64,
    /// Unit as written.
    unit: String,
}

/// Polarity spelling used on disk.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawPolarity {
    /// The participant must satisfy the criterion.
    Inclusion,
    /// Satisfying the criterion disqualifies the participant.
    Exclusion,
}

/// Criterion kind spelling used on disk.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawKind {
    /// Minimum or maximum age.
    Age,
    /// Required or excluded sex.
    Sex,
    /// Diagnosis or condition.
    Condition,
    /// Disease stage or severity.
    Stage,
    /// Prior treatment.
    PriorTreatment,
    /// Current medication.
    Medication,
    /// Laboratory value with comparator, threshold and unit.
    LabValue,
    /// Gene, variant or other molecular biomarker status.
    Biomarker,
    /// Performance status.
    PerformanceStatus,
    /// Pregnancy or contraception.
    Pregnancy,
    /// Comorbidity.
    Comorbidity,
    /// Medical procedure.
    Procedure,
    /// Lifestyle factor.
    Lifestyle,
    /// Consent and logistics.
    Consent,
    /// Anything else.
    Other,
}

/// Laboratory comparator spelling used on disk: the math symbols.
#[derive(Debug, Clone, Copy, Deserialize)]
enum RawComparator {
    /// Less than.
    #[serde(rename = "<")]
    Lt,
    /// Less than or equal to.
    #[serde(rename = "<=")]
    Le,
    /// Greater than.
    #[serde(rename = ">")]
    Gt,
    /// Greater than or equal to.
    #[serde(rename = ">=")]
    Ge,
    /// Equal to.
    #[serde(rename = "=")]
    Eq,
}

/// Default confidence when the on-disk line omits it.
const fn full_confidence() -> f32 {
    1.0
}

impl From<RawComparator> for LabComparator {
    fn from(raw: RawComparator) -> Self {
        match raw {
            RawComparator::Lt => Self::Lt,
            RawComparator::Le => Self::Le,
            RawComparator::Gt => Self::Gt,
            RawComparator::Ge => Self::Ge,
            RawComparator::Eq => Self::Eq,
        }
    }
}

impl From<RawLab> for LabCheck {
    fn from(raw: RawLab) -> Self {
        Self {
            name: raw.name,
            comparator: raw.comparator.into(),
            threshold: raw.threshold,
            unit: raw.unit,
        }
    }
}

impl From<RawSlots> for Slots {
    fn from(raw: RawSlots) -> Self {
        // `lab` mirrors the first entry of `labs`: old rule files carry only
        // `lab`, new ones carry both, so normalise to the full list once.
        let mut labs: Vec<LabCheck> = raw.labs.into_iter().map(LabCheck::from).collect();
        if labs.is_empty() {
            labs.extend(raw.lab.map(LabCheck::from));
        }
        Self {
            conditions: raw.conditions,
            drugs: raw.drugs,
            biomarkers: raw.biomarkers,
            lab: labs.first().cloned(),
            labs,
            time_window: raw.time_window,
            negated: raw.negated,
        }
    }
}

impl From<RawPolarity> for Polarity {
    fn from(raw: RawPolarity) -> Self {
        match raw {
            RawPolarity::Inclusion => Self::Inclusion,
            RawPolarity::Exclusion => Self::Exclusion,
        }
    }
}

/// Wire spelling of a criterion polarity, matching the on-disk names.
#[must_use]
pub fn polarity_name(polarity: Polarity) -> &'static str {
    match polarity {
        Polarity::Inclusion => "inclusion",
        Polarity::Exclusion => "exclusion",
    }
}

/// Wire spelling of a criterion kind, matching the on-disk `snake_case` names.
#[must_use]
pub fn kind_name(kind: CriterionKind) -> &'static str {
    match kind {
        CriterionKind::Age => "age",
        CriterionKind::Sex => "sex",
        CriterionKind::Condition => "condition",
        CriterionKind::Stage => "stage",
        CriterionKind::PriorTreatment => "prior_treatment",
        CriterionKind::Medication => "medication",
        CriterionKind::LabValue => "lab_value",
        CriterionKind::Biomarker => "biomarker",
        CriterionKind::PerformanceStatus => "performance_status",
        CriterionKind::Pregnancy => "pregnancy",
        CriterionKind::Comorbidity => "comorbidity",
        CriterionKind::Procedure => "procedure",
        CriterionKind::Lifestyle => "lifestyle",
        CriterionKind::Consent => "consent",
        CriterionKind::Other => "other",
    }
}

impl From<RawKind> for CriterionKind {
    fn from(raw: RawKind) -> Self {
        match raw {
            RawKind::Age => Self::Age,
            RawKind::Sex => Self::Sex,
            RawKind::Condition => Self::Condition,
            RawKind::Stage => Self::Stage,
            RawKind::PriorTreatment => Self::PriorTreatment,
            RawKind::Medication => Self::Medication,
            RawKind::LabValue => Self::LabValue,
            RawKind::Biomarker => Self::Biomarker,
            RawKind::PerformanceStatus => Self::PerformanceStatus,
            RawKind::Pregnancy => Self::Pregnancy,
            RawKind::Comorbidity => Self::Comorbidity,
            RawKind::Procedure => Self::Procedure,
            RawKind::Lifestyle => Self::Lifestyle,
            RawKind::Consent => Self::Consent,
            RawKind::Other => Self::Other,
        }
    }
}

impl From<RawCriterion> for Criterion {
    fn from(raw: RawCriterion) -> Self {
        Self {
            id: raw.id,
            polarity: raw.polarity.into(),
            kind: raw.kind.into(),
            slots: raw.slots.into(),
            confidence: raw.confidence,
            span: raw.span,
            text: raw.text,
        }
    }
}

impl From<RawRuleSet> for RuleSet {
    fn from(raw: RawRuleSet) -> Self {
        Self {
            trial_nct: raw.trial_nct,
            criteria: raw.criteria.into_iter().map(Criterion::from).collect(),
        }
    }
}

/// Errors raised while loading the parsed rules.
#[derive(Debug)]
pub enum RulesError {
    /// The rules file could not be read or decompressed.
    Io(std::io::Error),
    /// A rules line is not valid JSON in the expected shape.
    Json(serde_json::Error),
}

impl fmt::Display for RulesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "rules io error: {error}"),
            Self::Json(error) => write!(formatter, "rules JSON error: {error}"),
        }
    }
}

impl std::error::Error for RulesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for RulesError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for RulesError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Streams `rules.jsonl.zst` at `path` into a map keyed by trial NCT id.
///
/// Blank lines are skipped; every other line must deserialize into the
/// on-disk rule shape. Later lines for the same trial replace earlier ones.
///
/// # Errors
///
/// Returns [`RulesError`] when the file cannot be opened or decompressed, or
/// when a line is not valid JSON in the expected shape.
pub fn load_rules(path: &Path) -> Result<HashMap<String, RuleSet>, RulesError> {
    let decoder = zstd::stream::read::Decoder::new(File::open(path)?)?;
    let reader = BufReader::new(decoder);
    let mut rules = HashMap::new();
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let raw: RawRuleSet = serde_json::from_str(&line)?;
        let rule_set = RuleSet::from(raw);
        rules.insert(rule_set.trial_nct.clone(), rule_set);
    }
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};

    use browspriv_eligibility::{
        Criterion, CriterionKind, Evaluation, LabComparator, LabValue, PatientProfile, Polarity,
        evaluate_criterion,
    };

    use super::{RULES_FILE, RawCriterion, RulesError, kind_name, load_rules, polarity_name};

    /// Writes `lines` as a zstd-compressed rules file and returns its path.
    fn write_rules(dir: &Path, lines: &[&str]) -> PathBuf {
        let path = dir.join(RULES_FILE);
        let mut encoder =
            zstd::stream::write::Encoder::new(File::create(&path).expect("rules file"), 3)
                .expect("zstd encoder");
        for line in lines {
            writeln!(encoder, "{line}").expect("rules line");
        }
        encoder.finish().expect("zstd finish");
        path
    }

    #[test]
    fn loads_every_field_of_the_on_disk_shape() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = write_rules(
            dir.path(),
            &[
                r#"{"trial_nct":"NCT00000001","criteria":[{"id":0,"polarity":"inclusion","kind":"lab_value","slots":{"conditions":["diabetes"],"drugs":["metformin"],"lab":{"name":"creatinine","comparator":"<=","threshold":1.5,"unit":"mg/dL"},"time_window":"within 6 months","negated":true},"confidence":0.6,"span":[4,40],"text":"creatinine below 1.5 mg/dL"}]}"#,
                "",
                r#"{"trial_nct":"NCT00000002","criteria":[]}"#,
            ],
        );
        let rules = load_rules(&path).expect("rules load");
        assert_eq!(rules.len(), 2);

        let first = &rules["NCT00000001"];
        assert_eq!(first.criteria.len(), 1);
        let criterion = &first.criteria[0];
        assert_eq!(criterion.id, 0);
        assert_eq!(criterion.polarity, Polarity::Inclusion);
        assert_eq!(criterion.kind, CriterionKind::LabValue);
        assert_eq!(criterion.slots.conditions, vec!["diabetes".to_string()]);
        assert_eq!(criterion.slots.drugs, vec!["metformin".to_string()]);
        assert_eq!(
            criterion.slots.time_window.as_deref(),
            Some("within 6 months")
        );
        assert!(criterion.slots.negated);
        let lab = criterion.slots.lab.as_ref().expect("lab check");
        assert_eq!(lab.name, "creatinine");
        assert_eq!(lab.comparator, LabComparator::Le);
        assert!((lab.threshold - 1.5).abs() < f64::EPSILON);
        assert_eq!(lab.unit, "mg/dL");
        // The legacy single-lab shape is normalised into the multi-lab list.
        assert_eq!(criterion.slots.labs, vec![lab.clone()]);
        assert!((criterion.confidence - 0.6).abs() < f32::EPSILON);
        assert_eq!(criterion.span, (4, 40));
        assert_eq!(criterion.text, "creatinine below 1.5 mg/dL");

        assert_eq!(rules["NCT00000002"].criteria.len(), 0);
    }

    #[test]
    fn loads_the_multi_lab_shape_and_keeps_lab_as_the_first_check() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = write_rules(
            dir.path(),
            &[
                r#"{"trial_nct":"NCT00000004","criteria":[{"id":3,"polarity":"inclusion","kind":"lab_value","slots":{"lab":{"name":"hemoglobin","comparator":">=","threshold":9.0,"unit":"g/dL"},"labs":[{"name":"hemoglobin","comparator":">=","threshold":9.0,"unit":"g/dL"},{"name":"platelets","comparator":">=","threshold":100000.0,"unit":"cells/uL"}]}}]}"#,
            ],
        );
        let rules = load_rules(&path).expect("rules load");
        let criterion = &rules["NCT00000004"].criteria[0];
        let slots = &criterion.slots;
        assert_eq!(slots.labs.len(), 2);
        assert_eq!(slots.lab.as_ref(), Some(&slots.labs[0]));
        assert_eq!(slots.labs[1].name, "platelets");
        assert_eq!(slots.labs[1].comparator, LabComparator::Ge);

        // End to end: the loaded rule evaluates every lab, not just the first.
        let profile = PatientProfile {
            labs: vec![
                LabValue {
                    name: "hemoglobin".to_string(),
                    value: 9.5,
                    unit: "g/dL".to_string(),
                },
                LabValue {
                    name: "platelets".to_string(),
                    value: 120_000.0,
                    unit: "cells/uL".to_string(),
                },
            ],
            ..PatientProfile::default()
        };
        assert_eq!(
            evaluate_criterion(criterion, &profile).result,
            Evaluation::Satisfied
        );
        let low_platelets = PatientProfile {
            labs: vec![
                LabValue {
                    name: "hemoglobin".to_string(),
                    value: 9.5,
                    unit: "g/dL".to_string(),
                },
                LabValue {
                    name: "platelets".to_string(),
                    value: 90_000.0,
                    unit: "cells/uL".to_string(),
                },
            ],
            ..PatientProfile::default()
        };
        assert_eq!(
            evaluate_criterion(criterion, &low_platelets).result,
            Evaluation::Violated
        );
    }

    #[test]
    fn missing_optional_fields_get_defaults() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = write_rules(
            dir.path(),
            &[
                r#"{"trial_nct":"NCT00000003","criteria":[{"id":7,"polarity":"exclusion","kind":"pregnancy"}]}"#,
            ],
        );
        let rules = load_rules(&path).expect("rules load");
        let criterion = &rules["NCT00000003"].criteria[0];
        assert_eq!(criterion.polarity, Polarity::Exclusion);
        assert_eq!(criterion.kind, CriterionKind::Pregnancy);
        assert_eq!(criterion.slots, browspriv_eligibility::Slots::default());
        assert!((criterion.confidence - 1.0).abs() < f32::EPSILON);
        assert_eq!(criterion.span, (0, 0));
        assert_eq!(criterion.text, "");
    }

    #[test]
    fn malformed_lines_are_an_error() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = write_rules(dir.path(), &["not json"]);
        let error = load_rules(&path).expect_err("malformed line must fail");
        assert!(matches!(error, RulesError::Json(_)));
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let error = load_rules(&dir.path().join("absent.jsonl.zst")).expect_err("missing file");
        assert!(matches!(error, RulesError::Io(_)));
    }

    #[test]
    fn wire_names_match_the_on_disk_spelling() {
        let kinds = [
            (CriterionKind::Age, "age"),
            (CriterionKind::Sex, "sex"),
            (CriterionKind::Condition, "condition"),
            (CriterionKind::Stage, "stage"),
            (CriterionKind::PriorTreatment, "prior_treatment"),
            (CriterionKind::Medication, "medication"),
            (CriterionKind::LabValue, "lab_value"),
            (CriterionKind::Biomarker, "biomarker"),
            (CriterionKind::PerformanceStatus, "performance_status"),
            (CriterionKind::Pregnancy, "pregnancy"),
            (CriterionKind::Comorbidity, "comorbidity"),
            (CriterionKind::Procedure, "procedure"),
            (CriterionKind::Lifestyle, "lifestyle"),
            (CriterionKind::Consent, "consent"),
            (CriterionKind::Other, "other"),
        ];
        for (kind, name) in kinds {
            assert_eq!(kind_name(kind), name);
            // The same spelling deserializes back into the same kind.
            let raw: RawCriterion = serde_json::from_value(serde_json::json!({
                "id": 1,
                "polarity": "exclusion",
                "kind": name,
            }))
            .expect("raw criterion");
            let criterion = Criterion::from(raw);
            assert_eq!(criterion.kind, kind, "{name}");
            assert_eq!(criterion.polarity, Polarity::Exclusion, "{name}");
        }
        assert_eq!(polarity_name(Polarity::Inclusion), "inclusion");
        assert_eq!(polarity_name(Polarity::Exclusion), "exclusion");
    }
}
