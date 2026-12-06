//! BM25F field-weight configuration for the server's ranking.
//!
//! The server scores every query term per indexed field with the BM25F
//! formula of the engine's [`Bm25f`](browspriv_engine::Bm25f): each field
//! saturates independently and is multiplied by its weight before the field
//! contributions are summed. The weight vector is resolved in three layers,
//! later layers overriding earlier ones entry by entry:
//!
//! 1. the built-in default: both title fields `2.0`, eligibility text `1.5`,
//!    every other field `1.0`;
//! 2. `ranking.json` in the index directory;
//! 3. the `BROWS_PRIV_FIELD_WEIGHTS` environment variable.
//!
//! The environment variable is a comma-separated list of `field=weight`
//! entries. The JSON file is either a map of field names to weights or an
//! object with a `field_weights` member holding that map. `field` is a
//! canonical [`Field::name`] or one of the aliases `title` (both title
//! fields), `eligibility` and `mesh`. Unknown field names and non-finite or
//! negative weights are errors, never silently ignored, so a typo fails the
//! server start instead of quietly scoring with the wrong field.

use std::env;
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use browspriv_indexer::fields::{FIELD_COUNT, Field};
use serde_json::Value;

/// Environment variable that overrides the field weights.
pub const FIELD_WEIGHTS_ENV: &str = "BROWS_PRIV_FIELD_WEIGHTS";

/// File in the index directory that overrides the built-in field weights.
pub const RANKING_FILE: &str = "ranking.json";

/// Errors raised while resolving the field weights.
#[derive(Debug)]
pub enum RankingError {
    /// A field name is neither a canonical name nor a known alias.
    UnknownField(String),
    /// A weight is not a finite, non-negative number.
    InvalidWeight {
        /// Field name exactly as written in the configuration.
        field: String,
        /// Weight exactly as written in the configuration.
        value: String,
    },
    /// An entry is not of the form `field=weight`, or the input is empty.
    Malformed(String),
    /// `ranking.json` could not be read.
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        error: std::io::Error,
    },
    /// `ranking.json` is not valid JSON of the expected shape.
    Json {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        error: serde_json::Error,
    },
}

impl fmt::Display for RankingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownField(field) => write!(
                formatter,
                "unknown field name {field:?}; known names: {}",
                known_field_names()
            ),
            Self::InvalidWeight { field, value } => write!(
                formatter,
                "invalid weight for {field:?}: {value:?} (expected a finite, non-negative number)"
            ),
            Self::Malformed(message) => write!(formatter, "malformed field weights: {message}"),
            Self::Io { path, error } => {
                write!(formatter, "cannot read {}: {error}", path.display())
            }
            Self::Json { path, error } => {
                write!(formatter, "invalid JSON in {}: {error}", path.display())
            }
        }
    }
}

impl Error for RankingError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { error, .. } => Some(error),
            Self::Json { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// One BM25F weight per indexed field, indexed by [`Field::id`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankingConfig {
    /// Field weights in field-id order.
    weights: [f32; FIELD_COUNT],
}

impl Default for RankingConfig {
    /// Title `2.0`, eligibility text `1.5`, everything else `1.0`.
    fn default() -> Self {
        let mut weights = [1.0; FIELD_COUNT];
        weights[field_slot(Field::BriefTitle)] = 2.0;
        weights[field_slot(Field::OfficialTitle)] = 2.0;
        weights[field_slot(Field::EligibilityText)] = 1.5;
        Self { weights }
    }
}

impl RankingConfig {
    /// Every field weighted `1.0` (the BM25F-lite weighting the server used
    /// before field weights were configurable).
    #[must_use]
    pub const fn uniform() -> Self {
        Self {
            weights: [1.0; FIELD_COUNT],
        }
    }

    /// The weights in field-id order.
    #[must_use]
    pub const fn weights(&self) -> &[f32; FIELD_COUNT] {
        &self.weights
    }

    /// Weight of `field`.
    #[must_use]
    pub fn weight(&self, field: Field) -> f32 {
        self.weights[field_slot(field)]
    }

    /// Applies one `field=weight` entry on top of the current weights.
    ///
    /// A later entry for the same field wins; `title` sets both title fields,
    /// so `title=2,brief_title=1` leaves the official title at `2`.
    ///
    /// # Errors
    ///
    /// Returns [`RankingError::Malformed`] when the entry has no `=`,
    /// [`RankingError::UnknownField`] for an unknown field name and
    /// [`RankingError::InvalidWeight`] for a weight that is not a finite,
    /// non-negative number.
    pub fn apply_entry(&mut self, entry: &str) -> Result<(), RankingError> {
        let entry = entry.trim();
        let Some((name, value)) = entry.split_once('=') else {
            return Err(RankingError::Malformed(format!(
                "expected field=weight, got {entry:?}"
            )));
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(RankingError::Malformed(format!(
                "missing field name in {entry:?}"
            )));
        }
        let fields =
            resolve_field(name).ok_or_else(|| RankingError::UnknownField(name.to_owned()))?;
        let weight: f32 = value
            .trim()
            .parse()
            .map_err(|_| RankingError::InvalidWeight {
                field: name.to_owned(),
                value: value.trim().to_owned(),
            })?;
        if !weight.is_finite() || weight < 0.0 {
            return Err(RankingError::InvalidWeight {
                field: name.to_owned(),
                value: value.trim().to_owned(),
            });
        }
        for field in fields {
            self.weights[field_slot(field)] = weight;
        }
        Ok(())
    }

    /// Applies a comma-separated list of `field=weight` entries on top of the
    /// current weights.
    ///
    /// # Errors
    ///
    /// Returns the first [`RankingError`] of the list; an empty list is
    /// [`RankingError::Malformed`].
    pub fn apply_list(&mut self, text: &str) -> Result<(), RankingError> {
        if text.trim().is_empty() {
            return Err(RankingError::Malformed(
                "empty field weight list".to_owned(),
            ));
        }
        for entry in text.split(',') {
            self.apply_entry(entry)?;
        }
        Ok(())
    }

    /// Parses a `field=weight,field=weight` list on top of the default
    /// weights.
    ///
    /// # Errors
    ///
    /// See [`RankingConfig::apply_list`].
    pub fn parse(text: &str) -> Result<Self, RankingError> {
        let mut config = Self::default();
        config.apply_list(text)?;
        Ok(config)
    }

    /// Applies the field map of `ranking.json` content on top of the current
    /// weights.
    ///
    /// The document is either a map of field names to weights or an object
    /// with a `field_weights` member holding that map.
    ///
    /// # Errors
    ///
    /// Returns [`RankingError::Json`] for invalid JSON,
    /// [`RankingError::Malformed`] when the shape is not a weight map,
    /// [`RankingError::UnknownField`] for an unknown field name and
    /// [`RankingError::InvalidWeight`] for a bad weight value.
    pub fn apply_json(&mut self, text: &str) -> Result<(), RankingError> {
        let document: Value = serde_json::from_str(text).map_err(|error| RankingError::Json {
            path: PathBuf::from(RANKING_FILE),
            error,
        })?;
        let Value::Object(object) = document else {
            return Err(RankingError::Malformed(
                "ranking.json must contain a JSON object".to_owned(),
            ));
        };
        let weights = match object.get("field_weights") {
            Some(Value::Object(weights)) => weights,
            Some(_) => {
                return Err(RankingError::Malformed(
                    "field_weights must be an object".to_owned(),
                ));
            }
            None => &object,
        };
        for (name, value) in weights {
            let Some(weight) = value.as_f64() else {
                return Err(RankingError::Malformed(format!(
                    "weight of {name:?} must be a number"
                )));
            };
            #[allow(clippy::cast_possible_truncation)]
            // Weights are small; f32 is the scoring type.
            let weight = weight as f32;
            if !weight.is_finite() || weight < 0.0 {
                return Err(RankingError::InvalidWeight {
                    field: name.clone(),
                    value: value.to_string(),
                });
            }
            let fields =
                resolve_field(name).ok_or_else(|| RankingError::UnknownField(name.clone()))?;
            for field in fields {
                self.weights[field_slot(field)] = weight;
            }
        }
        Ok(())
    }

    /// Reads `ranking.json` from `index_dir` when present, otherwise keeps the
    /// default weights.
    ///
    /// # Errors
    ///
    /// Returns a [`RankingError`] when the file exists but cannot be read or
    /// parsed.
    pub fn from_index_dir(index_dir: &Path) -> Result<Self, RankingError> {
        let path = index_dir.join(RANKING_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).map_err(|error| RankingError::Io {
            path: path.clone(),
            error,
        })?;
        let mut config = Self::default();
        config.apply_json(&text)?;
        Ok(config)
    }

    /// Resolves the weights from the index directory and the environment.
    ///
    /// `ranking.json` is applied first, then `BROWS_PRIV_FIELD_WEIGHTS` when
    /// it is set.
    ///
    /// # Errors
    ///
    /// Returns a [`RankingError`] when the file cannot be read or parsed, or
    /// the environment entry is invalid.
    pub fn load(index_dir: &Path) -> Result<Self, RankingError> {
        let config = Self::from_index_dir(index_dir)?;
        Self::resolve(config, env::var(FIELD_WEIGHTS_ENV).ok().as_deref())
    }

    /// Applies an optional `BROWS_PRIV_FIELD_WEIGHTS` value on top of `config`.
    ///
    /// # Errors
    ///
    /// Returns a [`RankingError`] when the list is present but invalid.
    pub fn resolve(config: Self, environment: Option<&str>) -> Result<Self, RankingError> {
        match environment {
            Some(text) => {
                let mut config = config;
                config.apply_list(text)?;
                Ok(config)
            }
            None => Ok(config),
        }
    }
}

impl fmt::Display for RankingConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (slot, field) in Field::ALL.into_iter().enumerate() {
            if slot > 0 {
                formatter.write_str(",")?;
            }
            write!(formatter, "{}={}", field.name(), self.weights[slot])?;
        }
        Ok(())
    }
}

/// Slot of `field` in the weight array.
fn field_slot(field: Field) -> usize {
    usize::from(field.id())
}

/// Fields a configuration name sets, or `None` when the name is unknown.
///
/// Canonical [`Field::name`] values name one field; the aliases `title`,
/// `eligibility` and `mesh` name several.
fn resolve_field(name: &str) -> Option<Vec<Field>> {
    let name = name.trim().to_ascii_lowercase();
    if let Some(field) = Field::ALL
        .into_iter()
        .find(|field| field.name() == name.as_str())
    {
        return Some(vec![field]);
    }
    match name.as_str() {
        "title" => Some(vec![Field::BriefTitle, Field::OfficialTitle]),
        "eligibility" => Some(vec![Field::EligibilityText]),
        "mesh" => Some(vec![Field::MeshConditions]),
        _ => None,
    }
}

/// Comma-separated list of every accepted field name, for error messages.
fn known_field_names() -> String {
    let mut names: Vec<&str> = Field::ALL.iter().map(|field| field.name()).collect();
    names.extend(["title", "eligibility", "mesh"]);
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use browspriv_indexer::fields::Field;

    use super::{RANKING_FILE, RankingConfig, RankingError};

    fn assert_weight(config: RankingConfig, field: Field, expected: f32) {
        assert_eq!(config.weight(field), expected, "weight of {}", field.name());
    }

    #[test]
    fn default_weights_prefer_title_and_eligibility() {
        let config = RankingConfig::default();
        assert_weight(config, Field::BriefTitle, 2.0);
        assert_weight(config, Field::OfficialTitle, 2.0);
        assert_weight(config, Field::EligibilityText, 1.5);
        for field in [
            Field::Summary,
            Field::Description,
            Field::Conditions,
            Field::Interventions,
            Field::MeshConditions,
        ] {
            assert_weight(config, field, 1.0);
        }
        assert_weight(RankingConfig::uniform(), Field::BriefTitle, 1.0);
    }

    #[test]
    fn parses_aliases_and_canonical_names() {
        let config = RankingConfig::parse("title=3, summary=0.5, eligibility=2, mesh=0")
            .expect("valid weights");
        assert_weight(config, Field::BriefTitle, 3.0);
        assert_weight(config, Field::OfficialTitle, 3.0);
        assert_weight(config, Field::Summary, 0.5);
        assert_weight(config, Field::EligibilityText, 2.0);
        assert_weight(config, Field::MeshConditions, 0.0);
        assert_weight(config, Field::Conditions, 1.0);
    }

    #[test]
    fn later_entries_override_earlier_ones() {
        let config = RankingConfig::parse("title=3,brief_title=1").expect("valid weights");
        assert_weight(config, Field::BriefTitle, 1.0);
        assert_weight(config, Field::OfficialTitle, 3.0);
    }

    #[test]
    fn rejects_unknown_field_names() {
        let error = RankingConfig::parse("titel=2").expect_err("unknown field");
        assert!(matches!(error, RankingError::UnknownField(ref field) if field == "titel"));
        let message = error.to_string();
        assert!(message.contains("titel"), "{message}");
        assert!(message.contains("brief_title"), "{message}");
    }

    #[test]
    fn rejects_malformed_and_invalid_weights() {
        for text in ["", "title", "title=1,,summary=2", "=1"] {
            assert!(
                matches!(RankingConfig::parse(text), Err(RankingError::Malformed(_))),
                "{text:?} should be malformed"
            );
        }
        for text in ["title=abc", "title=", "title=-1", "title=NaN", "title=inf"] {
            assert!(
                matches!(
                    RankingConfig::parse(text),
                    Err(RankingError::InvalidWeight { .. })
                ),
                "{text:?} should be an invalid weight"
            );
        }
    }

    #[test]
    fn parses_ranking_json_flat_and_structured() {
        let mut config = RankingConfig::default();
        config
            .apply_json(r#"{"field_weights": {"title": 2.5, "summary": 0}}"#)
            .expect("structured");
        assert_weight(config, Field::BriefTitle, 2.5);
        assert_weight(config, Field::OfficialTitle, 2.5);
        assert_weight(config, Field::Summary, 0.0);
        assert_weight(config, Field::EligibilityText, 1.5);

        let mut config = RankingConfig::default();
        config.apply_json(r#"{"mesh": 0.25}"#).expect("flat map");
        assert_weight(config, Field::MeshConditions, 0.25);
        assert_weight(config, Field::BriefTitle, 2.0);

        let error = RankingConfig::default()
            .apply_json(r#"{"field_weights": {"nope": 1}}"#)
            .expect_err("unknown field");
        assert!(matches!(error, RankingError::UnknownField(_)));
        let error = RankingConfig::default()
            .apply_json(r#"{"field_weights": []}"#)
            .expect_err("wrong shape");
        assert!(matches!(error, RankingError::Malformed(_)));
        let error = RankingConfig::default()
            .apply_json(r#"{"title": "high"}"#)
            .expect_err("not a number");
        assert!(matches!(error, RankingError::Malformed(_)));
    }

    #[test]
    fn environment_overrides_file_entry_by_entry() {
        let file = RankingConfig::parse("title=3").expect("file weights");
        let resolved = RankingConfig::resolve(file, Some("summary=0.5")).expect("env weights");
        assert_weight(resolved, Field::BriefTitle, 3.0);
        assert_weight(resolved, Field::Summary, 0.5);
        let unchanged = RankingConfig::resolve(file, None).expect("no env");
        assert_eq!(unchanged, file);
    }

    #[test]
    fn reads_ranking_json_from_the_index_directory() {
        let dir = tempfile::tempdir().expect("temporary directory");
        assert_eq!(
            RankingConfig::from_index_dir(dir.path()).expect("missing file"),
            RankingConfig::default()
        );
        std::fs::write(
            dir.path().join(RANKING_FILE),
            r#"{"field_weights": {"brief_title": 4}}"#,
        )
        .expect("ranking file");
        let config = RankingConfig::from_index_dir(dir.path()).expect("ranking file");
        assert_weight(config, Field::BriefTitle, 4.0);
        assert_weight(config, Field::OfficialTitle, 2.0);
    }

    #[test]
    fn display_lists_every_field_in_id_order() {
        let text = RankingConfig::default().to_string();
        assert!(
            text.starts_with("brief_title=2,official_title=2,summary=1"),
            "{text}"
        );
        assert!(text.contains("eligibility_text=1.5"), "{text}");
        assert_eq!(text.matches('=').count(), 8);
    }
}
