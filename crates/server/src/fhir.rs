//! FHIR R4 `ResearchStudy` export of one stored trial record.
//!
//! The mapping follows the HL7 FHIR R4 (4.0.1) `ResearchStudy` resource
//! (`https://hl7.org/fhir/R4/researchstudy.html`, `StructureDefinition`
//! `ResearchStudy`). Only elements that exist in R4 are emitted, with no
//! `null` values and no empty strings: a record field the registry did not
//! provide is left out entirely. The export is a faithful reshaping of the
//! stored record - it never invents clinical data the registry record does
//! not contain.
//!
//! Points where R4 differs from later FHIR versions, and from a casual
//! guess, matter here:
//!
//! - `status` is required (1..1) with a *required* binding to the closed
//!   `ResearchStudyStatus` value set: `active`, `administratively-completed`,
//!   `approved`, `closed-to-accrual`, `closed-to-accrual-and-intervention`,
//!   `completed`, `disapproved`, `in-review`,
//!   `temporarily-closed-to-accrual`,
//!   `temporarily-closed-to-accrual-and-intervention`, `withdrawn`. R4 has
//!   no `unknown` and no `discontinued` code, so a registry status with no
//!   R4 equivalent falls back to `in-review` and says so in a `note` rather
//!   than emitting an invalid code.
//! - `location` is a `CodeableConcept` in R4 (it became a `Reference` only
//!   in R5), so a plain-text location per site is valid without separate
//!   `Location` resources. The site-list element is spelled `site` in R4
//!   and is a `Reference`, which this export does not fabricate.
//! - There is no `url` element in R4; the registry link rides in
//!   `relatedArtifact` instead.
//!
//! Fields with no stored source are omitted: `sponsor`,
//! `principalInvestigator`, `protocol`/`partOf` references, `contact`,
//! `focus`, `primaryPurposeType`, `reasonStopped` (no coded reason is
//! stored), and `enrollment` as a `Reference(Group)` - a participant count
//! cannot stand in for a `Group` resource, so the count is reported in a
//! `note` instead.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::SAFETY_STATEMENT;

/// Content type of the FHIR export(`application/fhir+json` per RFC 8615,
/// with the charset the rest of the API uses for JSON bodies).
pub const FHIR_CONTENT_TYPE: &str = "application/fhir+json; charset=utf-8";

/// Identifier system of the ClinicalTrials.gov registry.
const REGISTRY_SYSTEM: &str = "https://clinicaltrials.gov";

/// Canonical profile URL stamped into `meta.profile`.
const RESEARCH_STUDY_PROFILE: &str = "http://hl7.org/fhir/StructureDefinition/ResearchStudy";

/// Code system of the R4 `ResearchStudyPhase` value set.
const PHASE_SYSTEM: &str = "http://terminology.hl7.org/CodeSystem/research-study-phase";

/// Every registry status the store is known to carry (14 values over the
/// 9000-record snapshot, including the rare expanded-access ones), mapped
/// to the R4 `ResearchStudyStatus` code:
///
/// | Registry status | FHIR R4 `status` | Why |
/// |---|---|---|
/// | `RECRUITING` | `active` | Opened for accrual. |
/// | `ENROLLING_BY_INVITATION` | `active` | Opened for accrual, by invitation. |
/// | `ACTIVE_NOT_RECRUITING` | `closed-to-accrual` | Still running, no longer accruing. |
/// | `NOT_YET_RECRUITING` | `approved` | Approved and upcoming, not yet open. |
/// | `COMPLETED` | `completed` | Finished. |
/// | `TERMINATED` | `withdrawn` | Stopped early by the lead organization; R4 has no `discontinued` code. |
/// | `SUSPENDED` | `temporarily-closed-to-accrual` | Paused, may resume. |
/// | `WITHDRAWN` | `withdrawn` | Withdrawn by the lead organization. |
/// | `APPROVED_FOR_MARKETING` | `approved` | Approved for marketing. |
/// | `AVAILABLE` | `approved` | Available (expanded access). |
/// | `TEMPORARILY_NOT_AVAILABLE` | `temporarily-closed-to-accrual` | Temporarily unavailable. |
/// | `NO_LONGER_AVAILABLE` | `withdrawn` | No longer available; closest R4 code. |
/// | `WITHHELD` | `in-review` | No R4 equivalent; fallback, explained in a note. |
/// | `UNKNOWN` | `in-review` | R4 has no `unknown` code; fallback, explained in a note. |
///
/// A missing or unrecognized status also falls back to `in-review`.
#[must_use]
pub fn map_status(registry_status: Option<&str>) -> &'static str {
    match registry_status
        .map(str::trim)
        .filter(|status| !status.is_empty())
    {
        Some(status) => {
            // Registry codes are upper-case; compare case-insensitively so a
            // stray lower-case value still maps instead of falling back.
            let upper = status.to_ascii_uppercase();
            match upper.as_str() {
                "RECRUITING" | "ENROLLING_BY_INVITATION" => "active",
                "ACTIVE_NOT_RECRUITING" => "closed-to-accrual",
                "NOT_YET_RECRUITING" | "APPROVED_FOR_MARKETING" | "AVAILABLE" => "approved",
                "COMPLETED" => "completed",
                "TERMINATED" | "WITHDRAWN" | "NO_LONGER_AVAILABLE" => "withdrawn",
                "SUSPENDED" | "TEMPORARILY_NOT_AVAILABLE" => "temporarily-closed-to-accrual",
                _ => "in-review",
            }
        }
        None => "in-review",
    }
}

/// Whether the registry status had no faithful R4 code and fell back to
/// `in-review`, or was lossily mapped (`TERMINATED`/`NO_LONGER_AVAILABLE`
/// to `withdrawn`). The export explains those cases in a `note` so a
/// reader never mistakes the fallback for a registry assertion.
fn status_needs_note(registry_status: Option<&str>) -> bool {
    match registry_status.map(str::trim) {
        None | Some("") => true,
        Some(status) => {
            let upper = status.to_ascii_uppercase();
            matches!(
                upper.as_str(),
                "TERMINATED" | "NO_LONGER_AVAILABLE" | "WITHHELD" | "UNKNOWN"
            ) || !matches!(
                upper.as_str(),
                "RECRUITING"
                    | "ENROLLING_BY_INVITATION"
                    | "ACTIVE_NOT_RECRUITING"
                    | "NOT_YET_RECRUITING"
                    | "APPROVED_FOR_MARKETING"
                    | "AVAILABLE"
                    | "COMPLETED"
                    | "SUSPENDED"
                    | "TEMPORARILY_NOT_AVAILABLE"
                    | "WITHDRAWN"
            )
        }
    }
}

/// The R4 `ResearchStudy.phase` `CodeableConcept` for one registry phase
/// string (`NA`, `EARLY_PHASE1`, `PHASE1`, `PHASE1,PHASE2`, ...), or `None`
/// when the record carries no phase. The phase binding is only
/// *example*-strength in R4, so an unrecognized registry value still
/// exports faithfully as a text-only `CodeableConcept`.
#[must_use]
pub fn phase_concept(registry_phase: Option<&str>) -> Option<Value> {
    let raw = registry_phase?.trim();
    if raw.is_empty() {
        return None;
    }
    let parts: Vec<String> = raw
        .split(',')
        .map(|part| part.trim().to_ascii_uppercase())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    let code: Option<&str> = match parts
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["NA"] => Some("n-a"),
        ["EARLY_PHASE1"] => Some("early-phase-1"),
        ["PHASE1"] => Some("phase-1"),
        ["PHASE1", "PHASE2"] | ["PHASE2", "PHASE1"] => Some("phase-1-phase-2"),
        ["PHASE2"] => Some("phase-2"),
        ["PHASE2", "PHASE3"] | ["PHASE3", "PHASE2"] => Some("phase-2-phase-3"),
        ["PHASE3"] => Some("phase-3"),
        ["PHASE4"] => Some("phase-4"),
        _ => None,
    };
    Some(match code {
        Some(code) => json!({
            "coding": [{"system": PHASE_SYSTEM, "code": code}],
            "text": raw,
        }),
        None => json!({"text": raw}),
    })
}

/// Builds the FHIR R4 `ResearchStudy` resource for one stored record.
///
/// `fallback_id` is the NCT id from the request path, used only when the
/// record itself carries no usable `nct_id`. The result never contains a
/// `null` or an empty string.
#[must_use]
pub fn research_study(record: &Value, fallback_id: &str) -> Value {
    let mut resource = Map::new();
    resource.insert(
        "resourceType".to_owned(),
        Value::String("ResearchStudy".to_owned()),
    );

    let id = trimmed_str(record, "nct_id").or_else(|| {
        let fallback = fallback_id.trim();
        (!fallback.is_empty()).then(|| fallback.to_owned())
    });
    if let Some(id) = &id {
        resource.insert("id".to_owned(), Value::String(id.clone()));
    }

    resource.insert(
        "meta".to_owned(),
        json!({"profile": [RESEARCH_STUDY_PROFILE]}),
    );

    if let Some(id) = &id {
        resource.insert(
            "identifier".to_owned(),
            json!([{"system": REGISTRY_SYSTEM, "value": id}]),
        );
    }

    if let Some(title) =
        trimmed_str(record, "brief_title").or_else(|| trimmed_str(record, "official_title"))
    {
        resource.insert("title".to_owned(), Value::String(title));
    }

    let registry_status = trimmed_str(record, "status");
    resource.insert(
        "status".to_owned(),
        Value::String(map_status(registry_status.as_deref()).to_owned()),
    );

    let summary = trimmed_str(record, "summary");
    let description = trimmed_str(record, "description");
    if let Some(text) = summary.clone().or_else(|| description.clone()) {
        resource.insert("description".to_owned(), Value::String(text));
    }

    if let Some(phase) = phase_concept(trimmed_str(record, "phase").as_deref()) {
        resource.insert("phase".to_owned(), phase);
    }

    if let Some(study_type) = trimmed_str(record, "study_type") {
        resource.insert("category".to_owned(), json!([{"text": study_type}]));
    }

    let conditions = string_list(record, "conditions");
    if !conditions.is_empty() {
        resource.insert(
            "condition".to_owned(),
            Value::Array(
                conditions
                    .iter()
                    .map(|text| json!({"text": text}))
                    .collect(),
            ),
        );
    }

    let keywords = string_list(record, "keywords");
    if !keywords.is_empty() {
        resource.insert(
            "keyword".to_owned(),
            Value::Array(keywords.iter().map(|text| json!({"text": text})).collect()),
        );
    }

    let locations = location_texts(record);
    if !locations.is_empty() {
        resource.insert(
            "location".to_owned(),
            Value::Array(locations.iter().map(|text| json!({"text": text})).collect()),
        );
    }

    let period = period_value(record);
    if let Some(period) = period {
        resource.insert("period".to_owned(), period);
    }

    if let Some(id) = &id {
        resource.insert(
            "relatedArtifact".to_owned(),
            json!([{
                "type": "documentation",
                "url": format!("{REGISTRY_SYSTEM}/study/{id}"),
            }]),
        );
    }

    let arms = arm_values(record);
    if !arms.is_empty() {
        resource.insert("arm".to_owned(), Value::Array(arms));
    }

    resource.insert(
        "note".to_owned(),
        Value::Array(notes(
            record,
            id.as_deref(),
            summary.as_deref(),
            description.as_deref(),
        )),
    );

    Value::Object(resource)
}

/// The `note` annotations: the attribution/safety note first, then the
/// detailed registry description when `description` (rather than
/// `summary`) did not become the resource `description`, then the
/// enrollment count, then - only for a fallback or lossy status mapping -
/// what the registry status was and how it was exported.
fn notes(
    record: &Value,
    id: Option<&str>,
    summary: Option<&str>,
    description: Option<&str>,
) -> Vec<Value> {
    let mut notes = Vec::new();

    let mut safety = String::from("TrialScope export of the ClinicalTrials.gov record");
    if let Some(id) = id {
        safety.push(' ');
        safety.push_str(id);
    }
    if let Some(snapshot) = trimmed_str(record, "snapshot_date") {
        use std::fmt::Write as _;
        let _ = write!(safety, " (snapshot {snapshot})");
    }
    safety.push_str("; ");
    safety.push_str(SAFETY_STATEMENT);
    notes.push(json!({"text": safety}));

    // `summary` took the `description` slot; keep the detailed registry
    // description available instead of dropping it.
    if let (Some(summary), Some(description)) = (summary, description)
        && summary != description
    {
        notes.push(json!({"text": description}));
    }

    if let Some(enrollment) = record.get("enrollment").and_then(Value::as_u64) {
        notes.push(json!({
            "text": format!(
                "Registry enrollment count: {enrollment} (a count only; no FHIR Group resource is exported)."
            ),
        }));
    }

    if status_needs_note(trimmed_str(record, "status").as_deref()) {
        let mapped = map_status(trimmed_str(record, "status").as_deref());
        let text = match trimmed_str(record, "status") {
            Some(status) => format!(
                "Registry status {status} has no exact FHIR R4 ResearchStudy.status code; exported as \"{mapped}\"."
            ),
            None => format!(
                "No registry status is recorded; exported as \"{mapped}\" because FHIR R4 requires a status code and has no \"unknown\" code."
            ),
        };
        notes.push(json!({"text": text}));
    }

    notes
}

/// `arm` backbone elements from the record's `arms` list. R4 requires a
/// `name` (1..1), so registry arms without a label are skipped rather than
/// exported invalidly.
fn arm_values(record: &Value) -> Vec<Value> {
    let Some(arms) = record.get("arms").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for arm in arms {
        let Some(name) = trimmed_str(arm, "label") else {
            continue;
        };
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let mut value = json!({"name": name});
        if let Some(type_) = trimmed_str(arm, "type") {
            value["type"] = json!({"text": type_});
        }
        if let Some(arm_description) = trimmed_str(arm, "description") {
            value["description"] = Value::String(arm_description);
        }
        out.push(value);
    }
    out
}

/// Plain-text location labels for the R4 `location` `CodeableConcept`s.
///
/// Each stored location contributes `city, state, zip, country` (whichever
/// parts the registry provided; latitude/longitude have no text form and
/// the facility name is a site name, used only when nothing else exists).
/// Identical labels are deduplicated; when the record has no usable
/// locations, the `countries` list is used instead.
fn location_texts(record: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(locations) = record.get("locations").and_then(Value::as_array) {
        for location in locations {
            let parts: Vec<String> = ["city", "state", "zip", "country"]
                .iter()
                .filter_map(|key| trimmed_str(location, key))
                .collect();
            let text = if parts.is_empty() {
                trimmed_str(location, "facility")
            } else {
                Some(parts.join(", "))
            };
            if let Some(text) = text
                && seen.insert(text.to_lowercase())
            {
                out.push(text);
            }
        }
    }
    if out.is_empty() {
        out = string_list(record, "countries");
    }
    out
}

/// The `period` element from the registry `start_date`/`completion_date`,
/// keeping only values that are valid FHIR partial dates. `None` when
/// neither date survives validation (an empty `Period` is omitted rather
/// than emitted bare).
fn period_value(record: &Value) -> Option<Value> {
    let start = trimmed_str(record, "start_date").and_then(|date| valid_fhir_date(&date));
    let end = trimmed_str(record, "completion_date").and_then(|date| valid_fhir_date(&date));
    match (start, end) {
        (None, None) => None,
        (start, end) => {
            let mut period = Map::new();
            if let Some(start) = start {
                period.insert("start".to_owned(), Value::String(start));
            }
            if let Some(end) = end {
                period.insert("end".to_owned(), Value::String(end));
            }
            Some(Value::Object(period))
        }
    }
}

/// `FHIR date` validation for the registry's partial ISO dates:
/// `YYYY`, `YYYY-MM` or `YYYY-MM-DD` with a real calendar month/day.
fn valid_fhir_date(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let digits = |range: std::ops::Range<usize>| -> Option<u32> {
        let text = value.get(range)?;
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    };
    let year = digits(0..4)?;
    if !(1900..=2100).contains(&year) {
        return None;
    }
    match bytes.len() {
        4 => Some(value.to_owned()),
        7 if bytes.get(4) == Some(&b'-') => {
            let month = digits(5..7)?;
            (1..=12).contains(&month).then(|| value.to_owned())
        }
        10 if bytes.get(4) == Some(&b'-') && bytes.get(7) == Some(&b'-') => {
            let month = digits(5..7)?;
            let day = digits(8..10)?;
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            let days_in_month = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 if leap => 29,
                2 => 28,
                _ => return None,
            };
            ((1..=days_in_month).contains(&day)).then(|| value.to_owned())
        }
        _ => None,
    }
}

/// A trimmed, non-empty string field of a JSON object.
fn trimmed_str(object: &Value, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// A string-array field cleaned of blanks and duplicates (first wins).
fn string_list(record: &Value, key: &str) -> Vec<String> {
    let Some(values) = record.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for value in values {
        if let Some(text) = value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            && seen.insert(text.to_owned())
        {
            out.push(text.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};

    use super::{map_status, phase_concept, research_study};
    use crate::SAFETY_STATEMENT;

    /// Top-level keys of the FHIR R4 `ResearchStudy` resource (4.0.1
    /// `StructureDefinition` snapshot), excluding the shared `DomainResource`
    /// infrastructure this export never emits.
    const R4_TOP_LEVEL: &[&str] = &[
        "resourceType",
        "id",
        "meta",
        "identifier",
        "title",
        "protocol",
        "partOf",
        "status",
        "primaryPurposeType",
        "phase",
        "category",
        "focus",
        "condition",
        "contact",
        "relatedArtifact",
        "keyword",
        "location",
        "description",
        "enrollment",
        "period",
        "sponsor",
        "principalInvestigator",
        "site",
        "reasonStopped",
        "note",
        "arm",
        "objective",
    ];

    /// Codes of the R4 `ResearchStudyStatus` value set (required binding).
    const R4_STATUS_CODES: &[&str] = &[
        "active",
        "administratively-completed",
        "approved",
        "closed-to-accrual",
        "completed",
        "disapproved",
        "in-review",
        "temporarily-closed-to-accrual",
        "withdrawn",
    ];

    /// Asserts no `null` and no empty string anywhere in the value.
    fn assert_clean(value: &Value) {
        match value {
            Value::Null => panic!("null in export: {value}"),
            Value::String(text) => assert!(!text.is_empty(), "empty string in export"),
            Value::Array(items) => items.iter().for_each(assert_clean),
            Value::Object(map) => map.values().for_each(assert_clean),
            Value::Bool(_) | Value::Number(_) => {}
        }
    }

    /// A record shaped like the stored registry records, with every field
    /// the mapping consumes.
    fn rich_record() -> Value {
        json!({
            "nct_id": "NCT04080635",
            "brief_title": "Brodalumab therapeutic drug monitoring",
            "official_title": "Therapeutic Drug Monitoring of Brodalumab",
            "summary": "Brief summary text.",
            "description": "Detailed description text.",
            "status": "RECRUITING",
            "phase": "PHASE1,PHASE2",
            "study_type": "INTERVENTIONAL",
            "conditions": ["Psoriasis", "Psoriasis", ""],
            "keywords": ["Brodalumab"],
            "countries": ["Belgium"],
            "locations": [
                {"facility": "AZ Maria Middelares", "city": "Ghent", "state": "Oost-Vlaanderen", "zip": "9000", "country": "Belgium", "lat": 51.05, "lon": 3.71667},
                {"facility": "AZ Sint-Lucas", "city": "Ghent", "state": "Oost-Vlaanderen", "zip": "9000", "country": "Belgium", "lat": 51.05, "lon": 3.71667},
                {"facility": "Nowhere Clinic", "city": "", "state": "", "zip": "", "country": ""}
            ],
            "arms": [
                {"label": "Experimental arm", "type": "EXPERIMENTAL", "description": "Gets the drug.", "intervention_names": ["Drug: X"]},
                {"label": "", "type": "OTHER", "description": "Skipped: no label."}
            ],
            "enrollment": 100,
            "start_date": "2018-12-14",
            "completion_date": "2024-12-31",
            "snapshot_date": "2026-12-06",
        })
    }

    #[test]
    fn status_mapping_covers_every_registry_status_in_the_store() {
        let expected = [
            ("RECRUITING", "active"),
            ("ENROLLING_BY_INVITATION", "active"),
            ("ACTIVE_NOT_RECRUITING", "closed-to-accrual"),
            ("NOT_YET_RECRUITING", "approved"),
            ("COMPLETED", "completed"),
            ("TERMINATED", "withdrawn"),
            ("SUSPENDED", "temporarily-closed-to-accrual"),
            ("WITHDRAWN", "withdrawn"),
            ("APPROVED_FOR_MARKETING", "approved"),
            ("AVAILABLE", "approved"),
            ("TEMPORARILY_NOT_AVAILABLE", "temporarily-closed-to-accrual"),
            ("NO_LONGER_AVAILABLE", "withdrawn"),
            ("WITHHELD", "in-review"),
            ("UNKNOWN", "in-review"),
        ];
        for (registry, fhir) in expected {
            assert_eq!(map_status(Some(registry)), fhir, "{registry}");
            assert!(
                R4_STATUS_CODES.contains(&map_status(Some(registry))),
                "{registry} maps outside the R4 value set"
            );
        }
        // Missing and unrecognized statuses fall back inside the value set.
        assert_eq!(map_status(None), "in-review");
        assert_eq!(map_status(Some("")), "in-review");
        assert_eq!(map_status(Some("SOMETHING_ELSE")), "in-review");
    }

    #[test]
    fn research_study_shape_is_valid_r4() {
        let study = research_study(&rich_record(), "NCT04080635");
        assert_clean(&study);

        assert_eq!(study["resourceType"], "ResearchStudy");
        assert_eq!(study["id"], "NCT04080635");
        assert_eq!(
            study["meta"]["profile"][0],
            "http://hl7.org/fhir/StructureDefinition/ResearchStudy"
        );
        assert_eq!(
            study["identifier"],
            json!([{"system": "https://clinicaltrials.gov", "value": "NCT04080635"}])
        );
        assert_eq!(study["title"], "Brodalumab therapeutic drug monitoring");
        assert_eq!(study["status"], "active");
        assert_eq!(study["description"], "Brief summary text.");

        // Phase keeps the registry spelling as text beside the R4 code.
        assert_eq!(study["phase"]["coding"][0]["code"], "phase-1-phase-2");
        assert_eq!(
            study["phase"]["coding"][0]["system"],
            "http://terminology.hl7.org/CodeSystem/research-study-phase"
        );
        assert_eq!(study["phase"]["text"], "PHASE1,PHASE2");

        assert_eq!(study["category"], json!([{"text": "INTERVENTIONAL"}]));
        // Duplicates and blanks in the registry list collapse.
        assert_eq!(study["condition"], json!([{"text": "Psoriasis"}]));
        assert_eq!(study["keyword"], json!([{"text": "Brodalumab"}]));

        // The two Ghent sites share one label; the facility-only site uses
        // its facility name. R4 `location` is a CodeableConcept.
        assert_eq!(
            study["location"],
            json!([
                {"text": "Ghent, Oost-Vlaanderen, 9000, Belgium"},
                {"text": "Nowhere Clinic"}
            ])
        );

        assert_eq!(
            study["period"],
            json!({"start": "2018-12-14", "end": "2024-12-31"})
        );
        assert_eq!(
            study["relatedArtifact"],
            json!([{
                "type": "documentation",
                "url": "https://clinicaltrials.gov/study/NCT04080635"
            }])
        );

        // The label-less registry arm is skipped (R4 `arm.name` is 1..1).
        assert_eq!(
            study["arm"],
            json!([{
                "name": "Experimental arm",
                "type": {"text": "EXPERIMENTAL"},
                "description": "Gets the drug."
            }])
        );

        // No Reference-typed element is fabricated from a count or a name.
        for key in [
            "enrollment",
            "sponsor",
            "principalInvestigator",
            "site",
            "protocol",
            "partOf",
        ] {
            assert!(study.get(key).is_none(), "{key} must be omitted");
        }

        let notes: Vec<&str> = study["note"]
            .as_array()
            .expect("notes")
            .iter()
            .map(|note| note["text"].as_str().expect("note text"))
            .collect();
        assert!(
            notes.iter().any(|text| text.contains(SAFETY_STATEMENT)),
            "safety note verbatim: {notes:?}"
        );
        assert!(
            notes
                .iter()
                .any(|text| text.contains("ClinicalTrials.gov record NCT04080635"))
        );
        assert!(notes.contains(&"Detailed description text."));
        assert!(
            notes
                .iter()
                .any(|text| text.contains("enrollment count: 100"))
        );

        // Only R4 ResearchStudy elements appear at the top level.
        let keys: BTreeSet<&str> = study
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        for key in &keys {
            assert!(R4_TOP_LEVEL.contains(key), "non-R4 key {key}");
        }
    }

    #[test]
    fn phase_mapping_covers_the_registry_spellings() {
        let coded = [
            ("NA", "n-a"),
            ("EARLY_PHASE1", "early-phase-1"),
            ("PHASE1", "phase-1"),
            ("PHASE1,PHASE2", "phase-1-phase-2"),
            ("PHASE2", "phase-2"),
            ("PHASE2,PHASE3", "phase-2-phase-3"),
            ("PHASE3", "phase-3"),
            ("PHASE4", "phase-4"),
        ];
        for (registry, code) in coded {
            let concept = phase_concept(Some(registry)).expect("phase concept");
            assert_eq!(concept["coding"][0]["code"], code, "{registry}");
            assert_eq!(concept["text"], registry, "{registry}");
        }
        assert!(phase_concept(None).is_none());
        assert!(phase_concept(Some("  ")).is_none());
        // An unrecognized value stays faithful as text only.
        assert_eq!(
            phase_concept(Some("PHASE9")).expect("text concept"),
            json!({"text": "PHASE9"})
        );
    }

    #[test]
    fn period_keeps_partial_dates_and_drops_invalid_ones() {
        let base = |start: &str, end: &str| json!({"nct_id": "NCT00000001", "start_date": start, "completion_date": end});
        assert_eq!(
            research_study(&base("2018", "2024-12"), "NCT00000001")["period"],
            json!({"start": "2018", "end": "2024-12"})
        );
        // Month 13 and February 30th are not FHIR dates: dropped, not coerced.
        let study = research_study(&base("2018-13", "2024-02-30"), "NCT00000001");
        assert!(study.get("period").is_none(), "{study}");
        let study = research_study(&base("not-a-date", "2024-02-29"), "NCT00000001");
        assert_eq!(study["period"], json!({"end": "2024-02-29"}));
        let study = research_study(&base("2019-02-29", ""), "NCT00000001");
        assert!(study.get("period").is_none(), "{study}");
    }

    #[test]
    fn fallback_status_is_explained_in_a_note() {
        // The live-probe trial NCT04080635 carries registry status UNKNOWN.
        let record = json!({"nct_id": "NCT04080635", "status": "UNKNOWN"});
        let study = research_study(&record, "NCT04080635");
        assert_eq!(study["status"], "in-review");
        let texts: Vec<&str> = study["note"]
            .as_array()
            .expect("notes")
            .iter()
            .map(|note| note["text"].as_str().expect("note text"))
            .collect();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Registry status UNKNOWN")),
            "{texts:?}"
        );

        // TERMINATED maps lossily to withdrawn and says so.
        let record = json!({"nct_id": "NCT00000001", "status": "TERMINATED"});
        let study = research_study(&record, "NCT00000001");
        assert_eq!(study["status"], "withdrawn");
        let texts: Vec<&str> = study["note"]
            .as_array()
            .expect("notes")
            .iter()
            .map(|note| note["text"].as_str().expect("note text"))
            .collect();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Registry status TERMINATED")),
            "{texts:?}"
        );
    }

    #[test]
    fn minimal_and_missing_fields_export_cleanly() {
        // An empty record still yields a structurally valid resource: the
        // required status is present, everything else omitted.
        let study = research_study(&json!({}), "NCT00000001");
        assert_clean(&study);
        assert_eq!(study["resourceType"], "ResearchStudy");
        assert_eq!(study["id"], "NCT00000001");
        assert_eq!(study["status"], "in-review");
        assert!(study.get("title").is_none());
        assert!(study.get("description").is_none());
        assert!(study.get("period").is_none());
        let notes = study["note"].as_array().expect("notes");
        assert!(notes.iter().any(|note| {
            note["text"]
                .as_str()
                .is_some_and(|text| text.contains(SAFETY_STATEMENT))
        }));

        // Title falls back to the official title; location falls back to
        // the countries list when no usable locations are stored.
        let record = json!({
            "nct_id": "NCT00000002",
            "official_title": "Official only title",
            "countries": ["Canada", "Canada", ""],
            "status": "COMPLETED",
        });
        let study = research_study(&record, "NCT00000002");
        assert_eq!(study["title"], "Official only title");
        assert_eq!(study["location"], json!([{"text": "Canada"}]));
        assert_eq!(study["status"], "completed");
        assert!(
            study["note"]
                .as_array()
                .is_some_and(|notes| notes.len() == 1)
        );
    }
}
