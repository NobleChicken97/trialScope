//! Free-text patient-profile extraction.
//!
//! Turns the free-text notes of a match request into structured profile
//! fields, so the user can see, edit and correct what the extractor understood
//! before matching (PRD section 7.6, "Patient profile model").
//!
//! Conditions and medications come from the same MeSH/RxNorm concept
//! dictionary the query expander uses when it is available, with a small
//! lexicon fallback; age, sex, lab values, performance status and pregnancy
//! are pattern-based. Every extracted field carries the byte span of its
//! source text in the notes and a confidence, so the UI can show where each
//! value came from.
//!
//! Privacy: the notes and the extracted profile exist in memory for the
//! duration of the request only. Nothing in this module logs, caches or
//! stores them, and the request type's `Debug` is redacted.

use std::fmt;

use browspriv_eligibility::{LabValue, PatientProfile, Sex};
use browspriv_engine::concepts::ConceptDictionary;
use browspriv_engine::tokenizer::{Token, tokenize};
use serde::{Deserialize, Serialize};

use crate::SAFETY_STATEMENT;

/// Maximum number of conditions kept from one set of notes.
const MAX_CONDITIONS: usize = 8;

/// Maximum number of medications kept from one set of notes.
const MAX_MEDICATIONS: usize = 8;

/// Maximum number of lab values kept from one set of notes.
const MAX_LABS: usize = 8;

/// Highest accepted age, matching the server-side profile validation.
const MAX_AGE: u8 = 120;

/// Analyte names the lab extractor recognises.
const LAB_NAMES: &[&str] = &[
    "albumin",
    "alt",
    "ast",
    "bilirubin",
    "calcium",
    "creatinine",
    "egfr",
    "glucose",
    "hba1c",
    "hemoglobin",
    "haemoglobin",
    "inr",
    "lymphocytes",
    "neutrophils",
    "platelets",
    "potassium",
    "sodium",
    "wbc",
];

/// Unit parts accepted after a lab value (`mg/dL` splits into `mg` and `dl`).
const UNIT_PARTS: &[&str] = &[
    "mg", "g", "kg", "ml", "l", "dl", "ul", "mmol", "umol", "µmol", "iu", "u", "ng", "pg", "meq",
    "fl", "k", "m", "%",
];

/// Fallback condition lexicon, longest entries first.
///
/// Used only when the concept dictionary is unavailable (for example in unit
/// tests or a checkout without the ontology artifacts).
const CONDITION_LEXICON: &[&str] = &[
    "high blood pressure",
    "type 2 diabetes",
    "kidney disease",
    "heart failure",
    "breast cancer",
    "diabetes",
    "hypertension",
    "asthma",
    "depression",
    "arthritis",
    "hepatitis",
    "hiv",
];

/// Fallback medication lexicon.
const MEDICATION_LEXICON: &[&str] = &[
    "metformin",
    "lisinopril",
    "atorvastatin",
    "amlodipine",
    "metoprolol",
    "ibuprofen",
    "tamoxifen",
    "warfarin",
    "insulin",
    "aspirin",
];

/// Concept canonical names that are attributes, not conditions.
const CONCEPT_STOPLIST: &[&str] = &[
    "adolescent",
    "adult",
    "aged",
    "body height",
    "body weight",
    "boy",
    "child",
    "female",
    "girl",
    "humans",
    "infant",
    "male",
    "man",
    "men",
    "middle aged",
    "pregnancy",
    "woman",
    "women",
    "young adult",
];

/// Kind of one extracted profile field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// Age in whole years.
    Age,
    /// Sex.
    Sex,
    /// One condition.
    Condition,
    /// One medication.
    Medication,
    /// One laboratory value.
    Lab,
    /// ECOG performance status.
    PerformanceStatus,
    /// Pregnancy status.
    Pregnant,
}

/// Rank of a field kind, used to order fields that share a span start.
fn kind_rank(kind: FieldKind) -> u8 {
    match kind {
        FieldKind::Age => 0,
        FieldKind::Sex => 1,
        FieldKind::Condition => 2,
        FieldKind::Medication => 3,
        FieldKind::Lab => 4,
        FieldKind::PerformanceStatus => 5,
        FieldKind::Pregnant => 6,
    }
}

/// One field extracted from the notes, as returned by the API.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExtractedField {
    /// Which profile field was recognised.
    pub field: FieldKind,
    /// Human-readable value (`45`, `female`, `breast cancer`, `creatinine 1.2 mg/dL`).
    pub value: String,
    /// Half-open byte span of the source text in the notes: `[start, end)`.
    pub span: [usize; 2],
    /// Extractor confidence in `0..=1`.
    pub confidence: f32,
}

/// One extracted value with its source span and confidence.
#[derive(Debug, Clone, PartialEq)]
pub struct Found<T> {
    /// The extracted value.
    pub value: T,
    /// Half-open byte span in the notes.
    pub span: (usize, usize),
    /// Extractor confidence in `0..=1`.
    pub confidence: f32,
}

/// Structured fields extracted from one set of notes.
///
/// Scalar fields keep the first (leftmost) match; list fields keep every
/// deduplicated match in note order, capped per list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtractedProfile {
    /// Age in whole years.
    pub age_years: Option<Found<u8>>,
    /// Sex.
    pub sex: Option<Found<Sex>>,
    /// Conditions, in note order.
    pub conditions: Vec<Found<String>>,
    /// Medications, in note order.
    pub medications: Vec<Found<String>>,
    /// Laboratory values, in note order.
    pub labs: Vec<Found<LabValue>>,
    /// ECOG performance status.
    pub performance_status: Option<Found<u8>>,
    /// Pregnancy status.
    pub pregnant: Option<Found<bool>>,
}

/// Extracts structured profile fields from free-text `notes`.
///
/// Uses the process-wide MeSH/RxNorm concept dictionary when it is available
/// and the fallback lexicon otherwise.
#[must_use]
pub fn extract(notes: &str) -> ExtractedProfile {
    extract_with(notes, crate::search::extraction_dictionary())
}

/// Extracts with an explicit concept dictionary; `None` uses the lexicon.
#[must_use]
pub fn extract_with(notes: &str, dictionary: Option<&ConceptDictionary>) -> ExtractedProfile {
    let tokens = tokenize(notes);
    let mut profile = ExtractedProfile {
        age_years: extract_age(&tokens),
        sex: extract_sex(&tokens),
        performance_status: extract_performance_status(&tokens),
        pregnant: extract_pregnancy(&tokens),
        ..ExtractedProfile::default()
    };
    match dictionary {
        Some(dictionary) => extract_concepts(notes, dictionary, &mut profile),
        None => extract_lexicon(&tokens, &mut profile),
    }
    profile.labs = extract_labs(notes, &tokens);
    profile
}

/// Wire name of a sex value.
fn sex_value(sex: Sex) -> &'static str {
    match sex {
        Sex::Female => "female",
        Sex::Male => "male",
        Sex::Other => "other",
    }
}

/// Display value of one lab (`creatinine 1.2 mg/dL`).
fn lab_value(lab: &LabValue) -> String {
    let mut value = format!("{} {}", lab.name, lab.value);
    if !lab.unit.is_empty() {
        value.push(' ');
        value.push_str(&lab.unit);
    }
    value
}

impl ExtractedProfile {
    /// The extracted fields as API records, ordered by source span.
    #[must_use]
    pub fn fields(&self) -> Vec<ExtractedField> {
        let mut fields = Vec::new();
        if let Some(found) = &self.age_years {
            fields.push(ExtractedField {
                field: FieldKind::Age,
                value: found.value.to_string(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        if let Some(found) = &self.sex {
            fields.push(ExtractedField {
                field: FieldKind::Sex,
                value: sex_value(found.value).to_owned(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        for found in &self.conditions {
            fields.push(ExtractedField {
                field: FieldKind::Condition,
                value: found.value.clone(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        for found in &self.medications {
            fields.push(ExtractedField {
                field: FieldKind::Medication,
                value: found.value.clone(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        for found in &self.labs {
            fields.push(ExtractedField {
                field: FieldKind::Lab,
                value: lab_value(&found.value),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        if let Some(found) = &self.performance_status {
            fields.push(ExtractedField {
                field: FieldKind::PerformanceStatus,
                value: found.value.to_string(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        if let Some(found) = &self.pregnant {
            fields.push(ExtractedField {
                field: FieldKind::Pregnant,
                value: found.value.to_string(),
                span: [found.span.0, found.span.1],
                confidence: found.confidence,
            });
        }
        fields.sort_by(|left, right| {
            left.span
                .cmp(&right.span)
                .then_with(|| kind_rank(left.field).cmp(&kind_rank(right.field)))
        });
        fields
    }

    /// Merges the extracted fields under an explicit profile.
    ///
    /// Merge rule: explicit request fields win on conflict.
    ///
    /// - Scalar fields (age, sex, performance status, pregnancy) keep the
    ///   explicit value when it is present, and otherwise take the extracted
    ///   one.
    /// - Conditions and medications are the union: explicit entries first,
    ///   then extracted entries whose text is not already present
    ///   (case-insensitive).
    /// - Labs are the union by analyte name: an explicit lab for a name wins
    ///   over an extracted one.
    ///
    /// The notes stay in the merged profile for candidate search.
    #[must_use]
    pub fn merge(&self, explicit: &PatientProfile) -> PatientProfile {
        let mut merged = explicit.clone();
        if merged.age_days.is_none() {
            merged.age_days = self
                .age_years
                .as_ref()
                .map(|found| u32::from(found.value) * 365);
        }
        if merged.sex.is_none() {
            merged.sex = self.sex.as_ref().map(|found| found.value);
        }
        for found in &self.conditions {
            if !has_entry(&merged.conditions, &found.value) {
                merged.conditions.push(found.value.clone());
            }
        }
        for found in &self.medications {
            if !has_entry(&merged.medications, &found.value) {
                merged.medications.push(found.value.clone());
            }
        }
        for found in &self.labs {
            if !merged
                .labs
                .iter()
                .any(|lab| lab.name.eq_ignore_ascii_case(&found.value.name))
            {
                merged.labs.push(found.value.clone());
            }
        }
        if merged.performance_status.is_none() {
            merged.performance_status = self.performance_status.as_ref().map(|found| found.value);
        }
        if merged.pregnant.is_none() {
            merged.pregnant = self.pregnant.as_ref().map(|found| found.value);
        }
        merged
    }
}

/// Whether `entries` already contains `candidate`, ignoring ASCII case.
fn has_entry(entries: &[String], candidate: &str) -> bool {
    entries
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case(candidate))
}

/// Splits a leading ASCII digit run (at most three digits) off `term`.
fn digits_prefix(term: &str) -> Option<(u8, &str)> {
    let end = term
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(term.len());
    if end == 0 || end > 3 {
        return None;
    }
    let value = term[..end].parse().ok()?;
    Some((value, &term[end..]))
}

/// Extracts the age from year-based patterns.
///
/// Recognised: `45 year old`, `45-year-old`, `45yo`, `45 y/o`, `aged 45` and
/// `age 45`. A bare number is never an age.
fn extract_age(tokens: &[Token<'_>]) -> Option<Found<u8>> {
    for (index, token) in tokens.iter().enumerate() {
        if (token.term == "age" || token.term == "aged")
            && let Some(found) = age_after_cue(tokens, index)
        {
            return Some(found);
        }
        let Some((value, rest)) = digits_prefix(&token.term) else {
            continue;
        };
        if value > MAX_AGE {
            continue;
        }
        let rest = rest.trim_start_matches('-');
        if rest.starts_with("yo") || rest.starts_with("y/o") {
            return Some(Found {
                value,
                span: (token.start, token.end),
                confidence: 0.85,
            });
        }
        if rest.starts_with("year") || rest.starts_with("yr") {
            return Some(Found {
                value,
                span: (token.start, token.end),
                confidence: 0.9,
            });
        }
        if rest.is_empty()
            && let Some((end, confidence)) = following_year(tokens, index)
        {
            return Some(Found {
                value,
                span: (token.start, end),
                confidence,
            });
        }
    }
    None
}

/// The number after an `age`/`aged` cue, skipping `of`.
fn age_after_cue(tokens: &[Token<'_>], index: usize) -> Option<Found<u8>> {
    for candidate in tokens.iter().skip(index + 1).take(3) {
        if candidate.term == "of" {
            continue;
        }
        if let Ok(value) = candidate.term.parse::<u8>()
            && value <= MAX_AGE
        {
            return Some(Found {
                value,
                span: (tokens[index].start, candidate.end),
                confidence: 0.8,
            });
        }
        break;
    }
    None
}

/// End of a `year(s)` unit (and optional `old`) following a bare number.
fn following_year(tokens: &[Token<'_>], index: usize) -> Option<(usize, f32)> {
    let next = tokens.get(index + 1)?;
    if !(next.term.starts_with("year") || next.term.starts_with("yr")) {
        return None;
    }
    let mut end = next.end;
    if let Some(old) = tokens.get(index + 2)
        && old.term == "old"
    {
        end = old.end;
    }
    Some((end, 0.9))
}

/// Extracts the sex from the first sex word.
fn extract_sex(tokens: &[Token<'_>]) -> Option<Found<Sex>> {
    for token in tokens {
        let (sex, confidence) = match token.term.as_ref() {
            "female" => (Sex::Female, 0.9),
            "woman" | "women" | "girl" => (Sex::Female, 0.8),
            "male" => (Sex::Male, 0.9),
            "man" | "men" | "boy" => (Sex::Male, 0.8),
            _ => continue,
        };
        return Some(Found {
            value: sex,
            span: (token.start, token.end),
            confidence,
        });
    }
    None
}

/// Extracts an ECOG performance status (`ECOG 1`, `performance status 1`).
fn extract_performance_status(tokens: &[Token<'_>]) -> Option<Found<u8>> {
    for (index, token) in tokens.iter().enumerate() {
        if token.term != "ecog" && token.term != "performance" {
            continue;
        }
        let mut seen_status = token.term == "ecog";
        for candidate in tokens.iter().skip(index + 1).take(5) {
            match candidate.term.as_ref() {
                "status" | "ps" | "score" | "of" => {
                    seen_status = true;
                    continue;
                }
                _ => {}
            }
            if !seen_status {
                break;
            }
            if let Ok(value) = candidate.term.parse::<u8>()
                && value <= 4
            {
                return Some(Found {
                    value,
                    span: (token.start, candidate.end),
                    confidence: 0.9,
                });
            }
            break;
        }
    }
    None
}

/// Extracts pregnancy status, honouring a directly preceding negation.
fn extract_pregnancy(tokens: &[Token<'_>]) -> Option<Found<bool>> {
    for (index, token) in tokens.iter().enumerate() {
        match token.term.as_ref() {
            "non-pregnant" | "nonpregnant" => {
                return Some(Found {
                    value: false,
                    span: (token.start, token.end),
                    confidence: 0.8,
                });
            }
            "pregnant" | "pregnancy" => {
                let negation = index
                    .checked_sub(1)
                    .and_then(|previous| tokens.get(previous))
                    .filter(|previous| previous.term == "not" || previous.term == "non");
                let span = negation.map_or((token.start, token.end), |previous| {
                    (previous.start, token.end)
                });
                return Some(Found {
                    value: negation.is_none(),
                    span,
                    confidence: 0.8,
                });
            }
            _ => {}
        }
    }
    None
}

/// Whether a unit token like `mg/dl`, `g`, `%` or `10^9/l` follows a value.
fn is_unit(term: &str) -> bool {
    if !term
        .chars()
        .any(|character| character.is_ascii_alphabetic() || character == '%')
    {
        return false;
    }
    term.split('/').all(|part| {
        let part = part
            .trim_start_matches(|character: char| character.is_ascii_digit() || character == '^');
        part.is_empty() || UNIT_PARTS.contains(&part)
    })
}

/// Extracts `name value [unit]` laboratory values.
fn extract_labs(notes: &str, tokens: &[Token<'_>]) -> Vec<Found<LabValue>> {
    let mut labs = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if !LAB_NAMES.contains(&token.term.as_ref()) {
            index += 1;
            continue;
        }
        let mut cursor = index + 1;
        while let Some(separator) = tokens.get(cursor) {
            if matches!(
                separator.term.as_ref(),
                "of" | "is" | "was" | "at" | "level" | "levels" | "value"
            ) {
                cursor += 1;
                continue;
            }
            break;
        }
        let Some(number) = tokens.get(cursor) else {
            index += 1;
            continue;
        };
        let Ok(value) = number.term.as_ref().parse::<f64>() else {
            index += 1;
            continue;
        };
        let (unit, end) = match tokens.get(cursor + 1) {
            Some(candidate) if is_unit(&candidate.term) => {
                // Keep the unit as entered (`mg/dL`); tokens are lowercased.
                (
                    notes[candidate.start..candidate.end].to_owned(),
                    candidate.end,
                )
            }
            _ => (String::new(), number.end),
        };
        let confidence = if unit.is_empty() { 0.6 } else { 0.8 };
        labs.push(Found {
            value: LabValue {
                name: token.term.to_string(),
                value,
                unit,
            },
            span: (token.start, end),
            confidence,
        });
        index = cursor + 1;
        if labs.len() >= MAX_LABS {
            break;
        }
    }
    labs
}

/// Whether the token before `index` negates it.
fn negated(tokens: &[Token<'_>], index: usize) -> bool {
    index
        .checked_sub(1)
        .and_then(|previous| tokens.get(previous))
        .is_some_and(|token| {
            matches!(
                token.term.as_ref(),
                "no" | "not" | "without" | "denies" | "non"
            )
        })
}

/// Matches `phrase` at token `start`; returns its token count and end byte.
fn match_phrase(tokens: &[Token<'_>], start: usize, phrase: &str) -> Option<(usize, usize)> {
    let mut end = 0;
    let mut count = 0;
    for word in phrase.split(' ') {
        let token = tokens.get(start + count)?;
        if token.term != word {
            return None;
        }
        end = token.end;
        count += 1;
    }
    Some((count, end))
}

/// First lexicon entry matching at `start`, longest entry first.
fn first_phrase(
    tokens: &[Token<'_>],
    start: usize,
    lexicon: &[&'static str],
) -> Option<(usize, usize, &'static str)> {
    for phrase in lexicon {
        if let Some((count, end)) = match_phrase(tokens, start, phrase) {
            return Some((count, end, phrase));
        }
    }
    None
}

/// Lexicon fallback used when the concept dictionary is unavailable.
fn extract_lexicon(tokens: &[Token<'_>], profile: &mut ExtractedProfile) {
    let mut index = 0;
    while index < tokens.len() {
        let mut advance = 1;
        if !negated(tokens, index) {
            if let Some((count, end, phrase)) = first_phrase(tokens, index, CONDITION_LEXICON) {
                if profile.conditions.len() < MAX_CONDITIONS {
                    profile.conditions.push(Found {
                        value: phrase.to_owned(),
                        span: (tokens[index].start, end),
                        confidence: 0.5,
                    });
                }
                advance = count;
            } else if let Some((count, end, phrase)) =
                first_phrase(tokens, index, MEDICATION_LEXICON)
            {
                if profile.medications.len() < MAX_MEDICATIONS {
                    profile.medications.push(Found {
                        value: phrase.to_owned(),
                        span: (tokens[index].start, end),
                        confidence: 0.5,
                    });
                }
                advance = count;
            }
        }
        index += advance;
    }
}

/// Pushes an extracted concept unless the same canonical text is present.
fn push_concept(
    entries: &mut Vec<Found<String>>,
    canonical: &str,
    start: usize,
    end: usize,
    confidence: f32,
) {
    if entries
        .iter()
        .any(|found| found.value.eq_ignore_ascii_case(canonical))
    {
        return;
    }
    entries.push(Found {
        value: canonical.to_owned(),
        span: (start, end),
        confidence,
    });
}

/// Concept-dictionary extraction: `RxNorm` matches are medications, the rest
/// are conditions.
///
/// `MeSH` also carries drugs and lab analytes, so a canonical name that the
/// medication lexicon or the lab list knows is classified there, and a
/// canonical that is already a medication never becomes a condition.
fn extract_concepts(notes: &str, dictionary: &ConceptDictionary, profile: &mut ExtractedProfile) {
    let mut conditions: Vec<Found<String>> = Vec::new();
    let mut medications: Vec<Found<String>> = Vec::new();
    for matched in dictionary.match_text(notes) {
        let canonical = matched.canonical.as_str();
        if canonical.len() < 3
            || CONCEPT_STOPLIST
                .iter()
                .any(|stop| stop.eq_ignore_ascii_case(canonical))
            || LAB_NAMES
                .iter()
                .any(|name| name.eq_ignore_ascii_case(canonical))
        {
            continue;
        }
        let medication = matched.concept_id.starts_with("RXNORM:")
            || MEDICATION_LEXICON
                .iter()
                .any(|name| name.eq_ignore_ascii_case(canonical));
        if medication {
            push_concept(
                &mut medications,
                canonical,
                matched.start,
                matched.end,
                0.75,
            );
        } else {
            push_concept(&mut conditions, canonical, matched.start, matched.end, 0.75);
        }
    }
    conditions.retain(|found| {
        !medications
            .iter()
            .any(|medication| medication.value.eq_ignore_ascii_case(&found.value))
    });
    conditions.truncate(MAX_CONDITIONS);
    medications.truncate(MAX_MEDICATIONS);
    profile.conditions.extend(conditions);
    profile.medications.extend(medications);
}

/// Body of `POST /api/v1/profile/extract`.
///
/// The `Debug` implementation is redacted so the notes can never reach a log
/// through `{:?}`.
#[derive(Deserialize)]
pub struct ExtractRequest {
    /// Free-text description of the patient.
    #[serde(default)]
    pub notes: String,
}

impl fmt::Debug for ExtractRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExtractRequest")
            .field(
                "notes",
                &if self.notes.is_empty() {
                    "empty"
                } else {
                    "[redacted]"
                },
            )
            .finish()
    }
}

/// Response of `POST /api/v1/profile/extract`.
#[derive(Serialize)]
pub struct ExtractResponse {
    /// Fields recognised in the notes, ordered by source span.
    pub extracted: Vec<ExtractedField>,
    /// Safety statement.
    pub safety: &'static str,
}

impl ExtractResponse {
    /// Builds the response for `notes`.
    #[must_use]
    pub fn new(notes: &str) -> Self {
        Self {
            extracted: extract(notes).fields(),
            safety: SAFETY_STATEMENT,
        }
    }
}

#[cfg(test)]
mod tests {
    use browspriv_eligibility::{LabValue, PatientProfile, Sex};
    use browspriv_engine::concepts::ConceptDictionary;

    use super::{ExtractedProfile, FieldKind, Found, extract_with};

    /// Notes with every supported field type.
    const FULL_NOTES: &str = "45 year old female with breast cancer and type 2 diabetes \
        on metformin, creatinine 1.2 mg/dL, hemoglobin 9, ECOG 1, pregnant";

    fn text(notes: &str, span: (usize, usize)) -> &str {
        &notes[span.0..span.1]
    }

    #[test]
    fn extracts_age_from_every_supported_pattern() {
        for (notes, expected, span_text) in [
            ("a 45 year old patient", 45, "45 year old"),
            ("aged 45 with hypertension", 45, "aged 45"),
            ("45yo male", 45, "45yo"),
            ("45-year-old woman", 45, "45-year-old"),
            ("age 45", 45, "age 45"),
            ("age of 67", 67, "age of 67"),
        ] {
            let found = super::extract_age(&browspriv_engine::tokenize(notes)).expect(notes);
            assert_eq!(found.value, expected, "{notes}");
            assert_eq!(text(notes, found.span), span_text, "{notes}");
        }
    }

    #[test]
    fn a_bare_number_is_not_an_age() {
        let tokens = browspriv_engine::tokenize("type 2 diabetes, stage 3");
        assert_eq!(super::extract_age(&tokens), None);
    }

    #[test]
    fn extracts_sex_words() {
        for (notes, expected) in [
            ("female patient", Sex::Female),
            ("a woman", Sex::Female),
            ("male", Sex::Male),
            ("68 year old man", Sex::Male),
        ] {
            let found = super::extract_sex(&browspriv_engine::tokenize(notes)).expect(notes);
            assert_eq!(found.value, expected, "{notes}");
        }
    }

    #[test]
    fn extracts_labs_with_and_without_units() {
        let notes = "creatinine 1.2 mg/dL and hemoglobin 9 then potassium of 4.1 mmol/L";
        let labs = super::extract_labs(notes, &browspriv_engine::tokenize(notes));
        assert_eq!(
            labs.iter()
                .map(|found| found.value.clone())
                .collect::<Vec<_>>(),
            vec![
                LabValue {
                    name: "creatinine".to_owned(),
                    value: 1.2,
                    unit: "mg/dL".to_owned()
                },
                LabValue {
                    name: "hemoglobin".to_owned(),
                    value: 9.0,
                    unit: String::new()
                },
                LabValue {
                    name: "potassium".to_owned(),
                    value: 4.1,
                    unit: "mmol/L".to_owned()
                },
            ]
        );
        assert_eq!(labs[0].confidence, 0.8);
        assert_eq!(labs[1].confidence, 0.6);
    }

    #[test]
    fn extracts_performance_status() {
        for (notes, expected) in [
            ("ECOG 1", 1),
            ("ECOG performance status 2", 2),
            ("performance status 0", 0),
        ] {
            let found =
                super::extract_performance_status(&browspriv_engine::tokenize(notes)).expect(notes);
            assert_eq!(found.value, expected, "{notes}");
        }
        assert_eq!(
            super::extract_performance_status(&browspriv_engine::tokenize("ECOG 9")),
            None
        );
    }

    #[test]
    fn extracts_pregnancy_and_its_negation() {
        let found = super::extract_pregnancy(&browspriv_engine::tokenize("currently pregnant"))
            .expect("pregnant");
        assert!(found.value);
        let found = super::extract_pregnancy(&browspriv_engine::tokenize("not pregnant"))
            .expect("not pregnant");
        assert!(!found.value);
        assert_eq!(found.span, (0, "not pregnant".len()));
    }

    #[test]
    fn fallback_lexicon_extracts_conditions_and_medications() {
        let profile = extract_with(FULL_NOTES, None);
        let conditions: Vec<&str> = profile
            .conditions
            .iter()
            .map(|found| found.value.as_str())
            .collect();
        assert_eq!(conditions, vec!["breast cancer", "type 2 diabetes"]);
        let medications: Vec<&str> = profile
            .medications
            .iter()
            .map(|found| found.value.as_str())
            .collect();
        assert_eq!(medications, vec!["metformin"]);
        assert_eq!(profile.conditions[0].confidence, 0.5);
    }

    #[test]
    fn concept_dictionary_extracts_conditions_and_medications_with_spans() {
        let dictionary =
            ConceptDictionary::from_tsv(&["mesh\tMESH:D001943\tbreast neoplasms\tbreast cancer\n\
             mesh\tMESH:D003924\ttype 2 diabetes mellitus\ttype 2 diabetes\n\
             rxnorm\tRXNORM:6809\tmetformin\tmetformin\n\
             mesh\tMESH:D008687\tmetformin\tmetformin\n\
             mesh\tMESH:D000094\tcreatinine\tcreatinine\n\
             mesh\tMESH:D014930\twomen\twomen\n"])
            .expect("dictionary");
        let notes =
            "female with breast cancer taking metformin for type 2 diabetes, creatinine 1.2";
        let profile = extract_with(notes, Some(&dictionary));
        let conditions: Vec<&str> = profile
            .conditions
            .iter()
            .map(|found| found.value.as_str())
            .collect();
        assert_eq!(
            conditions,
            vec!["breast neoplasms", "type 2 diabetes mellitus"]
        );
        // A drug or a lab analyte recognised by MeSH is never a condition.
        assert_eq!(profile.medications.len(), 1);
        assert_eq!(profile.medications[0].value, "metformin");
        assert_eq!(text(notes, profile.conditions[0].span), "breast cancer");
        assert_eq!(text(notes, profile.medications[0].span), "metformin");
        assert_eq!(profile.conditions[0].confidence, 0.75);
    }

    #[test]
    fn every_field_of_the_full_example_is_extracted_with_a_correct_span() {
        let fields = extract_with(FULL_NOTES, None).fields();
        let kinds: Vec<FieldKind> = fields.iter().map(|field| field.field).collect();
        for expected in [
            FieldKind::Age,
            FieldKind::Sex,
            FieldKind::Condition,
            FieldKind::Medication,
            FieldKind::Lab,
            FieldKind::PerformanceStatus,
            FieldKind::Pregnant,
        ] {
            assert!(kinds.contains(&expected), "missing {expected:?}: {kinds:?}");
        }
        for field in &fields {
            let span = text(FULL_NOTES, (field.span[0], field.span[1]));
            assert!(!span.is_empty(), "{field:?}");
            assert_eq!(
                field.span[0],
                FULL_NOTES.find(span).expect("span starts at the match"),
                "{field:?}"
            );
        }
        // Fields are ordered by span start.
        assert!(
            fields
                .windows(2)
                .all(|pair| pair[0].span[0] <= pair[1].span[0])
        );
    }

    #[test]
    fn fields_are_ordered_by_span_and_carry_display_values() {
        let fields = extract_with("ECOG 1, 45yo male", None).fields();
        assert_eq!(fields[0].field, FieldKind::PerformanceStatus);
        assert_eq!(fields[0].value, "1");
        assert_eq!(fields[1].field, FieldKind::Age);
        assert_eq!(fields[1].value, "45");
        assert_eq!(fields[2].field, FieldKind::Sex);
        assert_eq!(fields[2].value, "male");
    }

    fn found<T>(value: T) -> Found<T> {
        Found {
            value,
            span: (0, 1),
            confidence: 0.9,
        }
    }

    fn extracted() -> ExtractedProfile {
        ExtractedProfile {
            age_years: Some(found(45)),
            sex: Some(found(Sex::Female)),
            conditions: vec![
                found("breast cancer".to_owned()),
                found("diabetes".to_owned()),
            ],
            medications: vec![found("metformin".to_owned())],
            labs: vec![found(LabValue {
                name: "creatinine".to_owned(),
                value: 1.2,
                unit: "mg/dL".to_owned(),
            })],
            performance_status: Some(found(1)),
            pregnant: Some(found(true)),
        }
    }

    #[test]
    fn merge_fills_missing_scalars_from_the_extraction() {
        let merged = extracted().merge(&PatientProfile::default());
        assert_eq!(merged.age_days, Some(45 * 365));
        assert_eq!(merged.sex, Some(Sex::Female));
        assert_eq!(merged.performance_status, Some(1));
        assert_eq!(merged.pregnant, Some(true));
        assert_eq!(merged.conditions, ["breast cancer", "diabetes"]);
        assert_eq!(merged.medications, ["metformin"]);
        assert_eq!(merged.labs.len(), 1);
    }

    #[test]
    fn merge_keeps_explicit_scalars_and_unions_the_lists() {
        let explicit = PatientProfile {
            age_days: Some(50 * 365),
            sex: Some(Sex::Male),
            conditions: vec!["Breast Cancer".to_owned(), "asthma".to_owned()],
            medications: vec!["lisinopril".to_owned()],
            labs: vec![LabValue {
                name: "Creatinine".to_owned(),
                value: 0.9,
                unit: "mg/dL".to_owned(),
            }],
            performance_status: Some(0),
            pregnant: Some(false),
            ..PatientProfile::default()
        };
        let merged = extracted().merge(&explicit);
        assert_eq!(merged.age_days, Some(50 * 365));
        assert_eq!(merged.sex, Some(Sex::Male));
        assert_eq!(merged.performance_status, Some(0));
        assert_eq!(merged.pregnant, Some(false));
        // Explicit entries first, then only non-duplicate extracted entries.
        assert_eq!(merged.conditions, ["Breast Cancer", "asthma", "diabetes"]);
        assert_eq!(merged.medications, ["lisinopril", "metformin"]);
        assert_eq!(merged.labs.len(), 1);
        assert!((merged.labs[0].value - 0.9).abs() < f64::EPSILON);
    }
}
