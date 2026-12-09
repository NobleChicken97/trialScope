//! Patient profile model.
//!
//! Profiles exist in memory for the duration of a request only: this crate
//! never logs, caches or stores them (PRD section 7.6 and `docs/safety.md`).

/// Sex as recorded in the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sex {
    /// Female.
    Female,
    /// Male.
    Male,
    /// Any other recorded value. Sex-specific criteria become unknown for it
    /// rather than violated, because the criterion vocabulary is binary.
    Other,
}

/// One laboratory value from the profile.
#[derive(Debug, Clone, PartialEq)]
pub struct LabValue {
    /// Analyte name as entered (`creatinine`).
    pub name: String,
    /// Measured value.
    pub value: f64,
    /// Unit as entered (`mg/dL`).
    pub unit: String,
}

/// A small structured patient profile.
///
/// Every field is optional or empty by default: missing information makes
/// criteria unknown, and unknown never excludes a trial.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PatientProfile {
    /// Age in days. Whole years are derived with 365-day years.
    pub age_days: Option<u32>,
    /// Sex, when provided.
    pub sex: Option<Sex>,
    /// Known conditions, free text as entered.
    pub conditions: Vec<String>,
    /// Current and past medications, free text as entered.
    pub medications: Vec<String>,
    /// Known molecular biomarkers, free text as entered (`EGFR T790M`,
    /// `BRAF V600E`, `ERBB2 amplification`).
    ///
    /// Empty means the profile does not carry biomarker information, which
    /// leaves biomarker criteria unknown rather than violated.
    pub biomarkers: Vec<String>,
    /// A few laboratory values.
    pub labs: Vec<LabValue>,
    /// ECOG performance status, when provided.
    pub performance_status: Option<u8>,
    /// Pregnancy status, when provided.
    pub pregnant: Option<bool>,
    /// Free-text notes. Never logged, and not used for matching.
    pub notes: String,
}

impl PatientProfile {
    /// Age in whole years, derived from [`Self::age_days`] with 365-day years.
    ///
    /// # Examples
    ///
    /// ```
    /// use browspriv_eligibility::PatientProfile;
    ///
    /// let profile = PatientProfile {
    ///     age_days: Some(30 * 365 + 364),
    ///     ..PatientProfile::default()
    /// };
    /// assert_eq!(profile.age_years(), Some(30));
    /// assert_eq!(PatientProfile::default().age_years(), None);
    /// ```
    #[must_use]
    pub fn age_years(&self) -> Option<u32> {
        self.age_days.map(|days| days / 365)
    }
}

#[cfg(test)]
mod tests {
    use super::{LabValue, PatientProfile};

    #[test]
    fn default_profile_is_empty() {
        let profile = PatientProfile::default();
        assert_eq!(profile.age_days, None);
        assert_eq!(profile.sex, None);
        assert_eq!(profile.conditions, [] as [String; 0]);
        assert_eq!(profile.medications, [] as [String; 0]);
        assert_eq!(profile.biomarkers, [] as [String; 0]);
        assert_eq!(profile.labs, [] as [LabValue; 0]);
        assert_eq!(profile.performance_status, None);
        assert_eq!(profile.pregnant, None);
        assert_eq!(profile.notes, "");
    }

    #[test]
    fn age_years_uses_365_day_years() {
        let profile = PatientProfile {
            age_days: Some(30 * 365 + 364),
            ..PatientProfile::default()
        };
        assert_eq!(profile.age_years(), Some(30));
        assert_eq!(PatientProfile::default().age_years(), None);
    }
}
