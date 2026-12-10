//! Indexed fields and text extraction from a parsed trial record.
//!
//! Each [`Field`] is one BM25F unit. A segment dictionary is shared by every
//! field of the segment, so a term is stored under the namespaced key
//! `"{field_id}:{term}"` ([`Field::term_key`]); sorting those keys by bytes is
//! exactly sorting by `(field, term)`.

use serde_json::Value;

/// Number of indexed fields.
pub const FIELD_COUNT: usize = 8;

// The engine repeats the field count for its cursor arrays (it must not depend
// on the indexer). A drift would silently truncate field tables, so it is a
// compile-time error rather than a runtime bug.
const _: () = assert!(FIELD_COUNT == browspriv_engine::segment_index::FIELD_COUNT);

/// One indexed field of the normalized trial record.
///
/// The discriminants are stable ids and are part of the segment term
/// namespace; changing them requires an index format version bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Field {
    /// Brief registry title (`brief_title`).
    BriefTitle = 0,
    /// Official registry title (`official_title`).
    OfficialTitle = 1,
    /// Registry brief summary (`summary`).
    Summary = 2,
    /// Registry detailed description (`description`).
    Description = 3,
    /// Condition names (`conditions[]`).
    Conditions = 4,
    /// Intervention names (`interventions[].name`).
    Interventions = 5,
    /// Free-text eligibility criteria (`eligibility_text`).
    EligibilityText = 6,
    /// `MeSH` condition terms (`mesh_conditions[].term`).
    MeshConditions = 7,
}

impl Field {
    /// All fields in id order.
    pub const ALL: [Self; FIELD_COUNT] = [
        Self::BriefTitle,
        Self::OfficialTitle,
        Self::Summary,
        Self::Description,
        Self::Conditions,
        Self::Interventions,
        Self::EligibilityText,
        Self::MeshConditions,
    ];

    /// Stable numeric id of the field, used in the term namespace.
    #[must_use]
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Field for a stable id, or `None` when the id is unknown.
    #[must_use]
    pub const fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::BriefTitle,
            1 => Self::OfficialTitle,
            2 => Self::Summary,
            3 => Self::Description,
            4 => Self::Conditions,
            5 => Self::Interventions,
            6 => Self::EligibilityText,
            7 => Self::MeshConditions,
            _ => return None,
        })
    }

    /// Human-readable field name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BriefTitle => "brief_title",
            Self::OfficialTitle => "official_title",
            Self::Summary => "summary",
            Self::Description => "description",
            Self::Conditions => "conditions",
            Self::Interventions => "interventions",
            Self::EligibilityText => "eligibility_text",
            Self::MeshConditions => "mesh_conditions",
        }
    }

    /// Extracts this field's text from a parsed trial record.
    ///
    /// Returns `None` when the field is absent, null, or empty after trimming.
    /// List fields are joined with a single space, in record order.
    #[must_use]
    pub fn extract(self, doc: &Value) -> Option<String> {
        match self {
            Self::BriefTitle => string_field(doc, "brief_title"),
            Self::OfficialTitle => string_field(doc, "official_title"),
            Self::Summary => string_field(doc, "summary"),
            Self::Description => string_field(doc, "description"),
            Self::Conditions => string_list(doc, "conditions"),
            Self::Interventions => object_list_field(doc, "interventions", "name"),
            Self::EligibilityText => string_field(doc, "eligibility_text"),
            Self::MeshConditions => object_list_field(doc, "mesh_conditions", "term"),
        }
    }

    /// Namespaced term key of `term` in this field inside a segment dictionary.
    #[must_use]
    pub fn term_key(self, term: &str) -> String {
        format!("{}:{term}", self.id())
    }

    /// Whether the builder stores token positions for this field by default.
    ///
    /// Positions exist for phrase queries. PRD decision D7 turns them on for
    /// the title, summary and eligibility text; every other field carries term
    /// frequencies only until a measurement says positions are worth their
    /// size there.
    #[must_use]
    pub const fn stores_positions(self) -> bool {
        matches!(
            self,
            Self::BriefTitle | Self::OfficialTitle | Self::Summary | Self::EligibilityText
        )
    }
}

/// Reads a non-empty trimmed string field.
fn string_field(doc: &Value, key: &str) -> Option<String> {
    let text = doc.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Reads an array of strings and joins the non-empty ones.
fn string_list(doc: &Value, key: &str) -> Option<String> {
    let values = doc.get(key)?.as_array()?;
    join_parts(values.iter().filter_map(Value::as_str))
}

/// Reads `doc[key][][field]` strings and joins the non-empty ones.
fn object_list_field(doc: &Value, key: &str, field: &str) -> Option<String> {
    let values = doc.get(key)?.as_array()?;
    join_parts(values.iter().filter_map(|value| value.get(field)?.as_str()))
}

/// Joins trimmed, non-empty parts with a space; `None` when nothing remains.
fn join_parts<'a>(parts: impl Iterator<Item = &'a str>) -> Option<String> {
    let joined = parts
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

/// Calls `visit` with each normalized token of `text`.
///
/// This is the index-side entry point to the one analyzer the whole system
/// uses: [`browspriv_engine::tokenize`]. It keeps biomedical joiners inside a
/// term (`HER2-positive`, `CD4+`, `1/2000`), so the term a segment
/// dictionary stores is byte-identical to the term a query is analyzed into.
/// The adapter exists because the builder consumes tokens through a
/// callback, while the engine returns a slice of tokens with byte offsets.
pub fn for_each_token(text: &str, mut visit: impl FnMut(&str)) {
    for token in browspriv_engine::tokenize(text) {
        visit(token.term.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Field, for_each_token};

    fn tokens(text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        for_each_token(text, |token| tokens.push(token.to_owned()));
        tokens
    }

    #[test]
    fn tokenizer_matches_the_engine_analyzer() {
        assert_eq!(
            tokens("HbA1c, BRCA-1/2! naïve"),
            ["hba1c", "brca-1/2", "naïve"]
        );
        assert_eq!(tokens("   "), Vec::<String>::new());
    }

    /// The index builder and the query side must agree term for term: the
    /// segment dictionary stores these keys and `beir_eval` scores the same
    /// keys. Before the analyzer was unified they disagreed on every joiner
    /// (`AMP-activated`, `0-dimensional`, `1/2000`, `CD4+`), which made the
    /// served ranking and the judged ranking describe different text.
    #[test]
    fn indexer_terms_equal_engine_terms() {
        let cases = [
            "AMP-activated protein kinase",
            "0-dimensional biomaterials show inductive properties.",
            "1/2000 in UK have abnormal PrP positivity.",
            "CD4+ T cells",
            "HER2-positive breast cancer",
            "5mg/dL 2.5 mg IL-6 TNF-α",
            "e.g. 1,000 genomes",
            "non-small cell lung cancer",
            "C++ and --placebo--",
            "糖尿病患者 CD4+ count",
            "naïve İstanbul",
        ];
        for text in cases {
            let mut indexed = Vec::new();
            for_each_token(text, |token| indexed.push(token.to_owned()));
            let engine: Vec<String> = browspriv_engine::tokenize(text)
                .into_iter()
                .map(|token| token.term.into_owned())
                .collect();
            assert_eq!(indexed, engine, "analyzer mismatch for {text:?}");
        }
    }

    #[test]
    fn extracts_text_and_list_fields() {
        let doc = json!({
            "brief_title": "  Breast Cancer Trial ",
            "official_title": null,
            "summary": "",
            "conditions": ["Breast Cancer", " ", "Obesity"],
            "interventions": [{"type": "DRUG", "name": "Tamoxifen"}, {"name": " "}],
            "mesh_conditions": [{"id": null, "term": "Breast Neoplasms"}],
        });

        assert_eq!(
            Field::BriefTitle.extract(&doc).as_deref(),
            Some("Breast Cancer Trial")
        );
        assert_eq!(Field::OfficialTitle.extract(&doc), None);
        assert_eq!(Field::Summary.extract(&doc), None);
        assert_eq!(
            Field::Conditions.extract(&doc).as_deref(),
            Some("Breast Cancer Obesity")
        );
        assert_eq!(
            Field::Interventions.extract(&doc).as_deref(),
            Some("Tamoxifen")
        );
        assert_eq!(
            Field::MeshConditions.extract(&doc).as_deref(),
            Some("Breast Neoplasms")
        );
        assert_eq!(Field::EligibilityText.extract(&doc), None);
    }

    #[test]
    fn ids_round_trip_and_term_keys_sort_by_field_then_term() {
        for field in Field::ALL {
            assert_eq!(Field::from_id(field.id()), Some(field));
            assert_eq!(Field::from_id(field.id() + 8), None);
        }
        assert_eq!(Field::BriefTitle.term_key("breast"), "0:breast");
        assert!(Field::BriefTitle.term_key("zebra") < Field::Summary.term_key("alpha"));
        assert!(Field::Summary.term_key("alpha") < Field::Summary.term_key("beta"));
    }
}
