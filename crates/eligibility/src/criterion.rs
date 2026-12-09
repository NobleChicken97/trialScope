//! Structured eligibility criterion rule model.
//!
//! The parser (a separate component) turns eligibility prose into
//! [`Criterion`] values; this module only defines the shape of that data. It is
//! plain Rust with no serialization dependency: the document-store layer owns
//! the on-disk encoding.

#![allow(clippy::module_name_repetitions)] // `Criterion` is the domain noun; `CriterionKind` reads better than `Kind`.

/// Whether a criterion is an inclusion or an exclusion criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Polarity {
    /// The participant must satisfy the criterion.
    Inclusion,
    /// Satisfying the criterion disqualifies the participant.
    Exclusion,
}

/// The type of an eligibility criterion, mirroring the PRD classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CriterionKind {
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
    ///
    /// A criterion that names a gene or variant is only decidable when the
    /// profile carries biomarker information; a profile without it leaves the
    /// criterion unknown, never violated.
    Biomarker,
    /// Performance status (ECOG or Karnofsky).
    PerformanceStatus,
    /// Pregnancy or contraception.
    Pregnancy,
    /// Comorbidity.
    Comorbidity,
    /// Medical procedure.
    Procedure,
    /// Lifestyle factor such as smoking.
    Lifestyle,
    /// Consent and logistics.
    Consent,
    /// Anything the parser could classify but not otherwise type.
    Other,
}

/// Comparator of a laboratory threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabComparator {
    /// Less than the threshold.
    Lt,
    /// Less than or equal to the threshold.
    Le,
    /// Greater than the threshold.
    Gt,
    /// Greater than or equal to the threshold.
    Ge,
    /// Equal to the threshold, within a small floating-point tolerance.
    Eq,
}

impl LabComparator {
    /// The mathematical symbol for the comparator.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_eligibility::LabComparator;
    ///
    /// assert_eq!(LabComparator::Ge.symbol(), ">=");
    /// assert_eq!(LabComparator::Lt.symbol(), "<");
    /// ```
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "=",
        }
    }
}

/// A laboratory check extracted from a criterion (`creatinine < 1.5 mg/dL`).
#[derive(Debug, Clone, PartialEq)]
pub struct LabCheck {
    /// Analyte name as written (`creatinine`).
    pub name: String,
    /// Comparison operator.
    pub comparator: LabComparator,
    /// Numeric threshold.
    pub threshold: f64,
    /// Unit as written (`mg/dL`). Values are only compared in the same unit.
    pub unit: String,
}

/// Structured slots extracted from criterion text.
///
/// Slots are best effort: an empty vector or `None` means the parser extracted
/// nothing, not that the criterion is irrelevant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slots {
    /// Conditions mentioned by the criterion.
    pub conditions: Vec<String>,
    /// Drugs mentioned by the criterion.
    pub drugs: Vec<String>,
    /// Genes, variants or other molecular biomarkers mentioned by the
    /// criterion (`EGFR`, `BRAF V600E`, `exon 19 deletion`).
    ///
    /// Empty means the parser found none, not that the criterion is
    /// irrelevant. A profile that carries no biomarker information leaves a
    /// biomarker criterion [`crate::Evaluation::Unknown`].
    pub biomarkers: Vec<String>,
    /// First laboratory check, when one was extracted.
    ///
    /// Mirrors the first entry of [`Slots::labs`]; kept for wire compatibility
    /// with rule files written before multi-lab support. Prefer
    /// [`Slots::lab_checks`] when evaluating.
    pub lab: Option<LabCheck>,
    /// Every laboratory check extracted from the criterion, in source order.
    ///
    /// The first entry is the same check as [`Slots::lab`]. A lab-value
    /// criterion is satisfied only when *every* check is satisfied (AND).
    pub labs: Vec<LabCheck>,
    /// Time window as written (`within 6 months`).
    pub time_window: Option<String>,
    /// Whether the criterion text negates the extracted concepts
    /// (`no history of`).
    pub negated: bool,
}

impl Slots {
    /// Every laboratory check, falling back to the legacy single `lab` field.
    ///
    /// `labs` is the full list; `lab` is only read when `labs` is empty, so
    /// rule files written before multi-lab support keep working.
    #[must_use]
    pub fn lab_checks(&self) -> &[LabCheck] {
        if !self.labs.is_empty() {
            return &self.labs;
        }
        match &self.lab {
            Some(check) => std::slice::from_ref(check),
            None => &[],
        }
    }
}

/// One structured eligibility criterion.
#[derive(Debug, Clone, PartialEq)]
pub struct Criterion {
    /// Identifier unique within the trial's rule set.
    pub id: u32,
    /// Inclusion or exclusion.
    pub polarity: Polarity,
    /// Classified criterion type.
    pub kind: CriterionKind,
    /// Extracted structured slots.
    pub slots: Slots,
    /// Parser confidence in `0.0..=1.0`.
    pub confidence: f32,
    /// Byte span of the original text, `(start, end)`.
    pub span: (u32, u32),
    /// Original criterion text.
    pub text: String,
}

impl Criterion {
    /// Builds a criterion with empty slots, full confidence and a span
    /// covering the whole text.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_eligibility::{Criterion, CriterionKind, Polarity};
    ///
    /// let criterion = Criterion::new(
    ///     7,
    ///     Polarity::Exclusion,
    ///     CriterionKind::Pregnancy,
    ///     "Pregnant or nursing",
    /// );
    /// assert_eq!(criterion.id, 7);
    /// assert!(criterion.slots.conditions.is_empty());
    /// assert_eq!(criterion.confidence, 1.0);
    /// ```
    #[must_use]
    pub fn new(id: u32, polarity: Polarity, kind: CriterionKind, text: impl Into<String>) -> Self {
        let text = text.into();
        let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
        Self {
            id,
            polarity,
            kind,
            slots: Slots::default(),
            confidence: 1.0,
            span: (0, end),
            text,
        }
    }
}

/// All criteria of one trial.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleSet {
    /// Trial registry identifier (`NCT...`).
    pub trial_nct: String,
    /// Criteria in source order.
    pub criteria: Vec<Criterion>,
}

impl RuleSet {
    /// Creates an empty rule set for a trial.
    #[must_use]
    pub fn new(trial_nct: impl Into<String>) -> Self {
        Self {
            trial_nct: trial_nct.into(),
            criteria: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Criterion, CriterionKind, LabCheck, LabComparator, Polarity, RuleSet, Slots};

    #[test]
    fn new_fills_defaults_and_covers_the_text() {
        let criterion = Criterion::new(
            7,
            Polarity::Inclusion,
            CriterionKind::Age,
            "18 years or older",
        );
        assert_eq!(criterion.id, 7);
        assert_eq!(criterion.polarity, Polarity::Inclusion);
        assert_eq!(criterion.kind, CriterionKind::Age);
        assert_eq!(criterion.slots, Slots::default());
        assert!((criterion.confidence - 1.0).abs() < f32::EPSILON);
        assert_eq!(criterion.span, (0, 17));
        assert_eq!(criterion.text, "18 years or older");
    }

    #[test]
    fn ruleset_new_is_empty() {
        let rules = RuleSet::new("NCT00000001");
        assert_eq!(rules.trial_nct, "NCT00000001");
        assert_eq!(rules.criteria, []);
    }

    #[test]
    fn comparator_symbols_are_exact() {
        assert_eq!(LabComparator::Lt.symbol(), "<");
        assert_eq!(LabComparator::Le.symbol(), "<=");
        assert_eq!(LabComparator::Gt.symbol(), ">");
        assert_eq!(LabComparator::Ge.symbol(), ">=");
        assert_eq!(LabComparator::Eq.symbol(), "=");
    }

    #[test]
    fn lab_checks_prefers_labs_and_falls_back_to_lab() {
        let check = LabCheck {
            name: "creatinine".to_string(),
            comparator: LabComparator::Lt,
            threshold: 1.5,
            unit: "mg/dL".to_string(),
        };
        let mut slots = Slots::default();
        let empty: [LabCheck; 0] = [];
        assert_eq!(slots.lab_checks(), empty);

        slots.lab = Some(check.clone());
        assert_eq!(slots.lab_checks(), std::slice::from_ref(&check));

        let second = LabCheck {
            name: "platelets".to_string(),
            comparator: LabComparator::Ge,
            threshold: 100_000.0,
            unit: "cells/uL".to_string(),
        };
        slots.labs = vec![check, second.clone()];
        assert_eq!(slots.lab_checks().len(), 2);
        assert_eq!(slots.lab_checks()[1], second);
    }
}
