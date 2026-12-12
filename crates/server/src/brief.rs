//! Structured result briefs built from the stored trial records.
//!
//! Search results and match entries carry a [`ResultBrief`]: the registry
//! fields a result card needs, cleaned and capped so the API response stays
//! small. The brief is built from the same record the snippet and trial detail
//! read; it never adds registry values that the record does not contain.

use std::collections::HashSet;

use browspriv_eligibility::{Polarity, RuleSet};
use serde::Serialize;
use serde_json::Value;

/// Parser confidence below which an eligibility criterion is reported as low
/// confidence.
pub const LOW_CONFIDENCE_THRESHOLD: f64 = 0.5;

/// Maximum characters of the registry summary kept in a brief.
const SUMMARY_MAX_CHARS: usize = 320;

/// Maximum country names kept in a brief.
const MAX_COUNTRIES: usize = 12;

/// Maximum condition names kept in a brief.
const MAX_CONDITIONS: usize = 12;

/// Maximum interventions kept in a brief.
const MAX_INTERVENTIONS: usize = 8;

/// Maximum primary outcome measures kept in a brief.
const MAX_PRIMARY_OUTCOMES: usize = 2;

/// One intervention listed in a result brief.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrialIntervention {
    /// Intervention name, cleaned.
    pub name: String,
    /// Registry intervention type (for example `DRUG`), or null when absent.
    #[serde(rename = "type")]
    pub type_: Option<String>,
}

/// Eligibility criterion counts shown on a result card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CriterionCounts {
    /// Criteria that include patients.
    pub inclusion: u32,
    /// Criteria that exclude patients.
    pub exclusion: u32,
    /// Criteria whose parser confidence is below
    /// [`LOW_CONFIDENCE_THRESHOLD`].
    pub low_confidence: u32,
}

impl CriterionCounts {
    /// Counts parsed rules, the source the trial detail endpoint serializes as
    /// `eligible_criteria`.
    #[must_use]
    pub(crate) fn from_rules(rules: &RuleSet) -> Self {
        let mut counts = Self::default();
        for criterion in &rules.criteria {
            match criterion.polarity {
                Polarity::Inclusion => {
                    counts.inclusion = counts.inclusion.saturating_add(1);
                }
                Polarity::Exclusion => {
                    counts.exclusion = counts.exclusion.saturating_add(1);
                }
            }
            if f64::from(criterion.confidence) < LOW_CONFIDENCE_THRESHOLD {
                counts.low_confidence = counts.low_confidence.saturating_add(1);
            }
        }
        counts
    }
}

/// Structured trial data for a search result or match entry.
///
/// Every field is present in the JSON response. An absent registry value is
/// `null` for a scalar and `[]` for a list; the whole brief is `null` only
/// when the stored record cannot be read.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ResultBrief {
    /// Recruitment status as reported by the registry.
    pub status: Option<String>,
    /// Phase string as reported by the registry.
    pub phase: Option<String>,
    /// Study type as reported by the registry.
    pub study_type: Option<String>,
    /// Registry start date.
    pub start_date: Option<String>,
    /// Registry completion date.
    pub completion_date: Option<String>,
    /// Registry last-update date.
    pub last_update_date: Option<String>,
    /// Target enrollment, or null when absent or outside the `u32` range.
    pub enrollment: Option<u32>,
    /// Cleaned country names, deduplicated and capped at 12.
    pub countries: Vec<String>,
    /// Cleaned condition names, deduplicated and capped at 12.
    pub conditions: Vec<String>,
    /// Cleaned interventions, deduplicated by name and capped at 8.
    pub interventions: Vec<TrialIntervention>,
    /// Cleaned registry summary, capped at 320 characters; null when empty.
    pub summary: Option<String>,
    /// Eligibility criterion counts.
    pub criteria: CriterionCounts,
    /// Minimum age in whole days, or null when absent.
    pub age_min_days: Option<u32>,
    /// Maximum age in whole days, or null when absent.
    pub age_max_days: Option<u32>,
    /// Registry sex eligibility code (for example `ALL`), or null.
    pub sex: Option<String>,
    /// Whether the registry accepts healthy volunteers, or null.
    pub healthy_volunteers: Option<bool>,
    /// Cleaned primary outcome measures, capped at 2.
    pub primary_outcomes: Vec<String>,
}

impl ResultBrief {
    /// Builds a brief from one stored trial record.
    ///
    /// Missing, null or mistyped fields become `null` or empty; the function
    /// never fails and never falls back to another field (for example, an
    /// absent `summary` is not replaced by `description`).
    #[must_use]
    pub fn from_record(doc: &Value) -> Self {
        Self {
            status: raw_string(doc, "status"),
            phase: raw_string(doc, "phase"),
            study_type: raw_string(doc, "study_type"),
            start_date: raw_string(doc, "start_date"),
            completion_date: raw_string(doc, "completion_date"),
            last_update_date: raw_string(doc, "last_update_date"),
            enrollment: unsigned(doc, "enrollment"),
            countries: cleaned_list(doc, "countries", MAX_COUNTRIES),
            conditions: cleaned_list(doc, "conditions", MAX_CONDITIONS),
            interventions: interventions(doc),
            summary: summary(doc),
            criteria: criterion_counts(doc),
            age_min_days: unsigned(doc, "min_age"),
            age_max_days: unsigned(doc, "max_age"),
            sex: raw_string(doc, "sex"),
            healthy_volunteers: doc.get("healthy_volunteers").and_then(Value::as_bool),
            primary_outcomes: primary_outcomes(doc),
        }
    }

    /// Builds a brief from stored JSON text.
    ///
    /// Returns `None` when the text is absent or not valid JSON, which is the
    /// case a caller reports as a `null` brief.
    #[must_use]
    pub(crate) fn from_record_text(raw: &str) -> Option<Self> {
        let doc: Value = serde_json::from_str(raw).ok()?;
        Some(Self::from_record(&doc))
    }

    /// Replaces the criterion counts with counts of the parsed rule set.
    ///
    /// Stored records do not carry `eligible_criteria`; the trial detail
    /// endpoint adds that list from the parsed rules. The brief uses the same
    /// source so the card and the detail sheet agree. Without rules the
    /// record's own counts (from `eligible_criteria`, when present) stay.
    #[must_use]
    pub(crate) fn with_rules(mut self, rules: Option<&RuleSet>) -> Self {
        if let Some(rules) = rules {
            self.criteria = CriterionCounts::from_rules(rules);
        }
        self
    }

    /// Approximate heap bytes retained by this brief, for the query cache.
    #[must_use]
    pub(crate) fn retained_bytes(&self) -> usize {
        let mut total = std::mem::size_of::<Self>();
        for value in [
            &self.status,
            &self.phase,
            &self.study_type,
            &self.start_date,
            &self.completion_date,
            &self.last_update_date,
            &self.summary,
            &self.sex,
        ] {
            total += value.as_ref().map_or(0, String::capacity);
        }
        total += string_vec_bytes(&self.countries);
        total += string_vec_bytes(&self.conditions);
        total += string_vec_bytes(&self.primary_outcomes);
        total += self.interventions.capacity() * std::mem::size_of::<TrialIntervention>();
        for intervention in &self.interventions {
            total += intervention.name.capacity();
            total += intervention.type_.as_ref().map_or(0, String::capacity);
        }
        total
    }
}

/// Heap bytes of a string vector: the vector buffer plus each string.
fn string_vec_bytes(values: &[String]) -> usize {
    std::mem::size_of_val(values) + values.iter().map(String::capacity).sum::<usize>()
}

/// Reads a non-empty raw registry string.
fn raw_string(doc: &Value, key: &str) -> Option<String> {
    doc.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

/// Reads a non-negative integer that fits in `u32`.
fn unsigned(doc: &Value, key: &str) -> Option<u32> {
    doc.get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

/// Cleans, deduplicates (case-insensitively) and caps a string list.
fn cleaned_list(doc: &Value, key: &str, cap: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let Some(values) = doc.get(key).and_then(Value::as_array) else {
        return out;
    };
    for value in values {
        if out.len() == cap {
            break;
        }
        let Some(value) = value.as_str() else {
            continue;
        };
        let value = clean_text(value);
        if !value.is_empty() && seen.insert(value.to_lowercase()) {
            out.push(value);
        }
    }
    out
}

/// Interventions with a non-empty name, deduplicated by lowercased name.
fn interventions(doc: &Value) -> Vec<TrialIntervention> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let Some(values) = doc.get("interventions").and_then(Value::as_array) else {
        return out;
    };
    for value in values {
        if out.len() == MAX_INTERVENTIONS {
            break;
        }
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .map_or_else(String::new, clean_text);
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        let type_ = value
            .get("type")
            .and_then(Value::as_str)
            .map(clean_text)
            .filter(|type_| !type_.is_empty());
        out.push(TrialIntervention { name, type_ });
    }
    out
}

/// The cleaned registry summary, or `None` when it is absent or empty.
fn summary(doc: &Value) -> Option<String> {
    doc.get("summary")
        .and_then(Value::as_str)
        .map(clean_text)
        .filter(|text| !text.is_empty())
        .map(|text| truncate_summary(&text, SUMMARY_MAX_CHARS))
}

/// Counts parsed criteria by polarity and parser confidence.
fn criterion_counts(doc: &Value) -> CriterionCounts {
    let mut counts = CriterionCounts::default();
    let Some(criteria) = doc.get("eligible_criteria").and_then(Value::as_array) else {
        return counts;
    };
    for criterion in criteria {
        match criterion.get("polarity").and_then(Value::as_str) {
            Some("inclusion") => {
                counts.inclusion = counts.inclusion.saturating_add(1);
            }
            Some("exclusion") => {
                counts.exclusion = counts.exclusion.saturating_add(1);
            }
            _ => {}
        }
        if criterion
            .get("confidence")
            .and_then(Value::as_f64)
            .is_some_and(|confidence| confidence < LOW_CONFIDENCE_THRESHOLD)
        {
            counts.low_confidence = counts.low_confidence.saturating_add(1);
        }
    }
    counts
}

/// Cleaned primary outcome measures, in record order and capped at 2.
fn primary_outcomes(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(outcomes) = doc.get("outcomes").and_then(Value::as_array) else {
        return out;
    };
    for outcome in outcomes {
        if out.len() == MAX_PRIMARY_OUTCOMES {
            break;
        }
        if outcome.get("kind").and_then(Value::as_str) != Some("primary") {
            continue;
        }
        let Some(measure) = outcome.get("measure").and_then(Value::as_str) else {
            continue;
        };
        let measure = clean_text(measure);
        if !measure.is_empty() {
            out.push(measure);
        }
    }
    out
}

/// Cleans registry text: decodes common entities, removes known `HTML` tags
/// and collapses whitespace.
///
/// Unknown angle-bracket text is preserved: eligibility criteria contain
/// comparisons such as `HbA1c < 7%`, and deleting them would corrupt medical
/// text.
fn clean_text(text: &str) -> String {
    let decoded = decode_entities(text);
    let stripped = strip_known_tags(&decoded);
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes the common `HTML` entities without double-decoding.
fn decode_entities(text: &str) -> String {
    // `&amp;` is decoded last so `&amp;lt;` becomes the literal `&lt;`
    // rather than `<`.
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Known tags, longest first, with whether removal leaves a word break.
const KNOWN_TAGS: &[(&str, bool)] = &[
    ("<br />", true),
    ("<br/>", true),
    ("<br>", true),
    ("</span>", false),
    ("</sub>", false),
    ("</sup>", false),
    ("</div>", true),
    ("</p>", true),
    ("<span", false),
    ("<div", true),
    ("<sub>", false),
    ("<sup>", false),
    ("<b>", false),
    ("</b>", false),
    ("<i>", false),
    ("</i>", false),
    ("<p>", true),
];

/// Removes only the known tags in [`KNOWN_TAGS`].
fn strip_known_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find('<') {
        out.push_str(&rest[..position]);
        let candidate = &rest[position..];
        if let Some((length, block)) = known_tag(candidate) {
            if block {
                out.push(' ');
            }
            rest = &candidate[length..];
        } else {
            out.push('<');
            rest = &candidate[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Matches one known tag at the start of `candidate`.
///
/// Returns the byte length to consume and whether the tag is block-level
/// (removal leaves a space). Opening `<span>` and `<div>` tags consume their
/// attributes up to `>`; an opening tag without `>` is left untouched.
fn known_tag(candidate: &str) -> Option<(usize, bool)> {
    for &(tag, block) in KNOWN_TAGS {
        if !starts_with_ignore_ascii_case(candidate, tag) {
            continue;
        }
        if (tag == "<span" || tag == "<div") && !attribute_boundary(candidate, tag.len()) {
            continue;
        }
        if tag == "<span" || tag == "<div" {
            return candidate.find('>').map(|end| (end + 1, block));
        }
        return Some((tag.len(), block));
    }
    None
}

/// Whether an opening tag is followed by whitespace or `>`.
fn attribute_boundary(candidate: &str, length: usize) -> bool {
    candidate[length..]
        .chars()
        .next()
        .is_some_and(|next| next == '>' || next.is_whitespace())
}

/// ASCII-case-insensitive prefix check on a UTF-8 slice boundary.
fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Caps `text` at `max_chars`, preferring the last complete sentence.
///
/// A cut at `. `, `! ` or `? ` keeps the punctuation and adds no ellipsis.
/// Without a sentence boundary the text is cut at the last space (or the hard
/// limit when there is none) and `…` is appended.
fn truncate_summary(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    let window = &chars[..max_chars];
    if let Some(index) = (0..window.len()).rev().find(|&index| {
        matches!(window[index], '.' | '!' | '?') && window.get(index + 1) == Some(&' ')
    }) {
        return chars[..=index].iter().collect();
    }
    let cut = window
        .iter()
        .rposition(|value| value.is_whitespace())
        .unwrap_or(window.len().saturating_sub(1));
    let mut truncated: String = chars[..cut].iter().collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        CriterionCounts, LOW_CONFIDENCE_THRESHOLD, ResultBrief, SUMMARY_MAX_CHARS,
        TrialIntervention, truncate_summary,
    };

    fn full_record() -> serde_json::Value {
        json!({
            "nct_id": "NCT00000001",
            "status": "COMPLETED",
            "phase": "NA",
            "study_type": "INTERVENTIONAL",
            "start_date": "2019-08-26",
            "completion_date": "2021-07-30",
            "last_update_date": "2020-07-23",
            "enrollment": 24,
            "countries": ["United States"],
            "conditions": ["Type 2 Diabetes"],
            "interventions": [{"name": "Education and Exercise Program", "type": "BEHAVIORAL"}],
            "summary": "The purpose of this two phase study is to develop and assess a program for low income adults with Type 2 Diabetes.",
            "eligible_criteria": [
                {"polarity": "inclusion", "confidence": 1.0},
                {"polarity": "inclusion", "confidence": 1.0},
                {"polarity": "inclusion", "confidence": 1.0},
                {"polarity": "inclusion", "confidence": 0.4},
                {"polarity": "inclusion", "confidence": 0.5},
                {"polarity": "exclusion", "confidence": 0.3}
            ],
            "min_age": 6575,
            "max_age": null,
            "sex": "ALL",
            "healthy_volunteers": false,
            "outcomes": [
                {"kind": "primary", "measure": "Change in habits measured using the Self-Report Habit Index"},
                {"kind": "secondary", "measure": "Change in body weight"},
                {"kind": "primary", "measure": "Change in exercise frequency"}
            ],
            "description": "This description must not be used as a summary fallback."
        })
    }

    #[test]
    fn a_full_record_maps_to_the_contract_shape() {
        let brief = ResultBrief::from_record(&full_record());
        assert_eq!(
            serde_json::to_value(&brief).expect("serialized brief"),
            json!({
                "status": "COMPLETED",
                "phase": "NA",
                "study_type": "INTERVENTIONAL",
                "start_date": "2019-08-26",
                "completion_date": "2021-07-30",
                "last_update_date": "2020-07-23",
                "enrollment": 24,
                "countries": ["United States"],
                "conditions": ["Type 2 Diabetes"],
                "interventions": [{"name": "Education and Exercise Program", "type": "BEHAVIORAL"}],
                "summary": "The purpose of this two phase study is to develop and assess a program for low income adults with Type 2 Diabetes.",
                "criteria": {"inclusion": 5, "exclusion": 1, "low_confidence": 2},
                "age_min_days": 6575,
                "age_max_days": null,
                "sex": "ALL",
                "healthy_volunteers": false,
                "primary_outcomes": ["Change in habits measured using the Self-Report Habit Index", "Change in exercise frequency"]
            })
        );
    }

    #[test]
    fn missing_fields_become_null_or_empty() {
        let brief = ResultBrief::from_record(&json!({"nct_id": "NCT00000001"}));
        assert_eq!(
            serde_json::to_value(&brief).expect("serialized brief"),
            json!({
                "status": null,
                "phase": null,
                "study_type": null,
                "start_date": null,
                "completion_date": null,
                "last_update_date": null,
                "enrollment": null,
                "countries": [],
                "conditions": [],
                "interventions": [],
                "summary": null,
                "criteria": {"inclusion": 0, "exclusion": 0, "low_confidence": 0},
                "age_min_days": null,
                "age_max_days": null,
                "sex": null,
                "healthy_volunteers": null,
                "primary_outcomes": []
            })
        );
        assert_eq!(brief.summary, None);
    }

    #[test]
    fn an_empty_summary_has_no_description_fallback() {
        let brief = ResultBrief::from_record(&json!({
            "summary": "   ",
            "description": "Only in the detailed description."
        }));
        assert_eq!(brief.summary, None);
    }

    #[test]
    fn entities_and_known_tags_are_cleaned() {
        let brief = ResultBrief::from_record(&json!({
            "summary": "A &amp; B &lt; C &gt; D &quot;E&quot; &#39;F&#39; &apos;G&apos; x&nbsp;y",
            "conditions": [
                "one<br>two <b>bold</b> <sub>2</sub> <span class=\"x\">span</span> <div>block</div> tail"
            ]
        }));
        assert_eq!(
            brief.summary.as_deref(),
            Some("A & B < C > D \"E\" 'F' 'G' x y")
        );
        assert_eq!(
            brief.conditions,
            vec!["one two bold 2 span block tail".to_owned()]
        );
    }

    #[test]
    fn entities_decode_without_double_decoding() {
        let brief = ResultBrief::from_record(&json!({
            "summary": "&amp;lt; stays literal"
        }));
        assert_eq!(brief.summary.as_deref(), Some("&lt; stays literal"));
    }

    #[test]
    fn unknown_angle_bracket_text_is_preserved() {
        let brief = ResultBrief::from_record(&json!({
            "summary": "HbA1c < 7% and <spanish> is not a tag; <b>bold</b> is",
            "conditions": ["HbA1c < 7%"]
        }));
        assert_eq!(
            brief.summary.as_deref(),
            Some("HbA1c < 7% and <spanish> is not a tag; bold is")
        );
        assert_eq!(brief.conditions, vec!["HbA1c < 7%".to_owned()]);
    }

    #[test]
    fn every_known_br_variant_is_removed() {
        let brief = ResultBrief::from_record(&json!({
            "summary": "a<br>b<br/>c<br />d"
        }));
        assert_eq!(brief.summary.as_deref(), Some("a b c d"));
    }

    #[test]
    fn a_short_summary_is_not_truncated() {
        let brief = ResultBrief::from_record(&json!({"summary": "Short summary."}));
        assert_eq!(brief.summary.as_deref(), Some("Short summary."));
    }

    #[test]
    fn a_long_summary_cuts_at_the_last_sentence_boundary() {
        let summary = format!("First sentence. Second sentence! {}", "x".repeat(400));
        let brief = ResultBrief::from_record(&json!({"summary": summary}));
        assert_eq!(
            brief.summary.as_deref(),
            Some("First sentence. Second sentence!")
        );
    }

    #[test]
    fn a_long_summary_without_a_boundary_gets_an_ellipsis() {
        let summary = "word ".repeat(100);
        let brief = ResultBrief::from_record(&json!({"summary": summary}));
        let truncated = brief.summary.expect("summary");
        assert!(truncated.ends_with('…'), "{truncated}");
        assert!(
            truncated.chars().count() <= SUMMARY_MAX_CHARS,
            "{truncated}"
        );
        assert!(!truncated.ends_with(" …"), "{truncated}");
    }

    #[test]
    fn a_boundary_after_the_cap_is_ignored() {
        let summary = format!(
            "{} Then a late sentence. {}",
            "x".repeat(400),
            "y".repeat(20)
        );
        let truncated = truncate_summary(&summary, SUMMARY_MAX_CHARS);
        assert!(truncated.ends_with('…'), "{truncated}");
    }

    #[test]
    fn a_single_long_word_is_hard_cut() {
        let truncated = truncate_summary(&"a".repeat(400), SUMMARY_MAX_CHARS);
        assert_eq!(truncated.chars().count(), SUMMARY_MAX_CHARS);
        assert!(truncated.ends_with('…'), "{truncated}");
    }

    #[test]
    fn criteria_are_counted_by_polarity_and_confidence() {
        let brief = ResultBrief::from_record(&full_record());
        assert_eq!(
            brief.criteria,
            CriterionCounts {
                inclusion: 5,
                exclusion: 1,
                low_confidence: 2
            }
        );
        // Exactly the threshold is not low confidence.
        let at_threshold = ResultBrief::from_record(&json!({
            "eligible_criteria": [{"polarity": "inclusion", "confidence": LOW_CONFIDENCE_THRESHOLD}]
        }));
        assert_eq!(at_threshold.criteria.low_confidence, 0);
    }

    #[test]
    fn conditions_and_countries_dedupe_and_cap() {
        let mut conditions: Vec<String> =
            (0..15).map(|index| format!("Condition {index}")).collect();
        conditions.push("condition 0".to_owned());
        let brief = ResultBrief::from_record(&json!({"conditions": conditions}));
        assert_eq!(brief.conditions.len(), 12);
        assert_eq!(brief.conditions[0], "Condition 0");
        assert_eq!(brief.conditions[11], "Condition 11");

        let countries = vec!["United States"; 15];
        let brief = ResultBrief::from_record(&json!({"countries": countries}));
        assert_eq!(brief.countries, vec!["United States".to_owned()]);
    }

    #[test]
    fn interventions_dedupe_by_name_and_cap() {
        let interventions: Vec<serde_json::Value> = (0..10)
            .map(|index| json!({"name": format!("Intervention {index}"), "type": "DRUG"}))
            .collect();
        let mut interventions = interventions;
        interventions.push(json!({"name": "intervention 0", "type": "OTHER"}));
        interventions.push(json!({"name": "   ", "type": "OTHER"}));
        let brief = ResultBrief::from_record(&json!({"interventions": interventions}));
        assert_eq!(brief.interventions.len(), 8);
        assert_eq!(brief.interventions[0].name, "Intervention 0");
        assert_eq!(brief.interventions[0].type_.as_deref(), Some("DRUG"));

        let missing_type = ResultBrief::from_record(&json!({"interventions": [{"name": "Drug"}]}));
        assert_eq!(
            missing_type.interventions,
            vec![TrialIntervention {
                name: "Drug".to_owned(),
                type_: None
            }]
        );
    }

    #[test]
    fn primary_outcomes_skip_secondary_and_cap_at_two() {
        let brief = ResultBrief::from_record(&full_record());
        assert_eq!(
            brief.primary_outcomes,
            vec![
                "Change in habits measured using the Self-Report Habit Index".to_owned(),
                "Change in exercise frequency".to_owned()
            ]
        );
    }

    #[test]
    fn enrollment_and_ages_respect_the_u32_range() {
        let brief = ResultBrief::from_record(&json!({
            "enrollment": u32::MAX,
            "min_age": u32::MAX,
            "max_age": u64::from(u32::MAX) + 1
        }));
        assert_eq!(brief.enrollment, Some(u32::MAX));
        assert_eq!(brief.age_min_days, Some(u32::MAX));
        assert_eq!(brief.age_max_days, None);

        let brief = ResultBrief::from_record(&json!({
            "enrollment": -1,
            "min_age": 1.5,
            "max_age": "65"
        }));
        assert_eq!(brief.enrollment, None);
        assert_eq!(brief.age_min_days, None);
        assert_eq!(brief.age_max_days, None);
    }

    #[test]
    fn rules_replace_record_criteria_counts() {
        use browspriv_eligibility::{Criterion, CriterionKind, Polarity, RuleSet};

        let mut rules = RuleSet::new("NCT00000001");
        let mut include = Criterion::new(
            0,
            Polarity::Inclusion,
            CriterionKind::Condition,
            "Diagnosis of diabetes",
        );
        include.confidence = 0.4;
        let exclude = Criterion::new(1, Polarity::Exclusion, CriterionKind::Age, "Under 18 years");
        rules.criteria = vec![include, exclude];

        let record = json!({
            "eligible_criteria": [{"polarity": "inclusion", "confidence": 1.0}]
        });
        let brief = ResultBrief::from_record(&record).with_rules(Some(&rules));
        assert_eq!(
            brief.criteria,
            CriterionCounts {
                inclusion: 1,
                exclusion: 1,
                low_confidence: 1
            }
        );

        // Without rules, the record's own counts stay in place.
        let record_only = ResultBrief::from_record(&record).with_rules(None);
        assert_eq!(
            record_only.criteria,
            CriterionCounts {
                inclusion: 1,
                exclusion: 0,
                low_confidence: 0
            }
        );
    }

    #[test]
    fn a_record_that_cannot_be_parsed_has_no_brief() {
        assert_eq!(ResultBrief::from_record_text(""), None);
        assert_eq!(ResultBrief::from_record_text("{not json"), None);
        let brief =
            ResultBrief::from_record_text(r#"{"status": "RECRUITING"}"#).expect("valid record");
        assert_eq!(brief.status.as_deref(), Some("RECRUITING"));
    }
}
