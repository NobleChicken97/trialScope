//! Shared server state: the on-disk segments, the in-memory document store,
//! the attribute columns, the index manifest and the query cache.
//!
//! Segments and attributes are opened once at startup. The document store
//! (`docs.jsonl.zst`, one JSON record per line, document id = line number) is
//! streamed into memory once: short metadata for every trial plus the raw JSON
//! line, so trial detail can return the full normalized record without a
//! second decompression pass. Per-document token lengths are recomputed here
//! with the same field extraction and tokenizer the index builder used, since
//! format v1 does not store per-document field lengths on disk.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use browspriv_eligibility::RuleSet;
use browspriv_indexer::SegmentError;
use browspriv_indexer::attributes::{Attributes, AttributesError};
use browspriv_indexer::fields::{FIELD_COUNT, Field, for_each_token};
use browspriv_indexer::segment_reader::SegmentReader;
use serde_json::Value;

use crate::metrics::Metrics;
use crate::ranking::{RankingConfig, RankingError};
use crate::rules::{self, RulesError};
use crate::search::SearchResult;

/// Default index directory, relative to the working directory.
pub const DEFAULT_INDEX_DIR: &str = "data/indexes/v2";

/// Default document store directory, relative to the working directory.
pub const DEFAULT_STORE_DIR: &str = "data/parsed/v1";

/// Default parsed-rules directory, relative to the working directory.
pub const DEFAULT_RULES_DIR: &str = "data/eligibility/v1";

/// Index manifest file name written by the checkpoint-5 builder.
pub const INDEX_MANIFEST_FILE: &str = "index.manifest.txt";

/// Subdirectory of the index root that holds one directory per segment.
pub const SEGMENTS_DIR: &str = "segments";

/// Maximum number of cached result sets before the cache is cleared.
pub const CACHE_CAPACITY: usize = 256;

/// Short metadata of one trial, kept in memory for search results.
#[derive(Debug, Clone)]
pub struct TrialMeta {
    /// ClinicalTrials.gov identifier.
    pub nct_id: String,
    /// Brief registry title.
    pub brief_title: Option<String>,
    /// Recruitment status as reported by the registry.
    pub status: Option<String>,
    /// Phase string as reported by the registry, e.g. `PHASE1,PHASE2`.
    pub phase: Option<String>,
    /// Condition names.
    pub conditions: Vec<String>,
    /// Brief summary.
    pub summary: Option<String>,
}

/// Key of the query cache: the index version plus the normalized query and
/// requested result count.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    /// Index version the cached results were computed against.
    pub index_version: String,
    /// Normalized query text (trimmed, collapsed whitespace, lowercased).
    pub query: String,
    /// Requested number of results.
    pub k: usize,
}

impl CacheKey {
    /// Builds a cache key, normalizing the query text.
    #[must_use]
    pub fn new(index_version: &str, query: &str, k: usize) -> Self {
        Self {
            index_version: index_version.to_owned(),
            query: normalize_query(query),
            k,
        }
    }
}

/// Normalizes a query for caching: trimmed, lowercased and with every run of
/// whitespace collapsed to one space.
#[must_use]
pub fn normalize_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Everything the request handlers need, shared behind an `Arc`.
pub struct AppState {
    /// Root of the on-disk index.
    pub index_dir: PathBuf,
    /// Directory the parsed eligibility rules were loaded from.
    pub rules_dir: PathBuf,
    /// Parsed eligibility rules per trial, keyed by NCT id.
    pub rules: HashMap<String, RuleSet>,
    /// Opened segments, sorted by directory name.
    pub segments: Vec<SegmentReader>,
    /// Short metadata per document, indexed by document id.
    pub docs: Vec<TrialMeta>,
    /// Raw JSON line per document, indexed by document id.
    pub raw_docs: Vec<String>,
    /// NCT id to document id.
    pub doc_ids: HashMap<String, u32>,
    /// Token length per document, summed over every indexed field.
    pub doc_lengths: Vec<u32>,
    /// Average document length in tokens.
    pub avgdl: f32,
    /// Token length per document and field, indexed by document id then
    /// field id.
    pub field_lengths: Vec<[u32; FIELD_COUNT]>,
    /// Average token length per field over the documents carrying it.
    pub field_avgdl: [f32; FIELD_COUNT],
    /// BM25F field weights, resolved from the defaults, `ranking.json` and
    /// `BROWS_PRIV_FIELD_WEIGHTS` at startup.
    pub ranking: RankingConfig,
    /// Attribute columns (filter and ranking inputs).
    pub attributes: Attributes,
    /// Index version from the manifest.
    pub index_version: String,
    /// Snapshot date of the registry data.
    pub snapshot_date: String,
    /// Number of dictionary entries, summed over segments.
    pub term_count: usize,
    /// Per-instance metrics registry served at `/metrics`.
    pub metrics: Arc<Metrics>,
    /// Query result cache, tied to the index version through [`CacheKey`].
    cache: Mutex<HashMap<CacheKey, Vec<SearchResult>>>,
}

impl fmt::Debug for AppState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppState")
            .field("index_dir", &self.index_dir)
            .field("rules_dir", &self.rules_dir)
            .field("rules", &self.rules.len())
            .field("segments", &self.segments.len())
            .field("docs", &self.docs.len())
            .field("index_version", &self.index_version)
            .field("snapshot_date", &self.snapshot_date)
            .field("term_count", &self.term_count)
            .finish_non_exhaustive()
    }
}

/// Errors raised while loading the server state.
#[derive(Debug)]
pub enum StateError {
    /// A file could not be read or written.
    Io(std::io::Error),
    /// A document store line is not valid JSON.
    Json(serde_json::Error),
    /// A segment could not be opened or failed validation.
    Segment(SegmentError),
    /// The attribute columns could not be opened.
    Attributes(AttributesError),
    /// The parsed eligibility rules could not be loaded.
    Rules(RulesError),
    /// The BM25F field weights are invalid.
    Ranking(RankingError),
    /// The manifest is missing a value or disagrees with the data on disk.
    Manifest(String),
}

impl fmt::Display for StateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "io error: {error}"),
            Self::Json(error) => write!(formatter, "document store JSON error: {error}"),
            Self::Segment(error) => write!(formatter, "segment error: {error}"),
            Self::Attributes(error) => write!(formatter, "attributes error: {error}"),
            Self::Rules(error) => write!(formatter, "rules error: {error}"),
            Self::Ranking(error) => write!(formatter, "ranking error: {error}"),
            Self::Manifest(message) => write!(formatter, "manifest error: {message}"),
        }
    }
}

impl std::error::Error for StateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Segment(error) => Some(error),
            Self::Attributes(error) => Some(error),
            Self::Rules(error) => Some(error),
            Self::Ranking(error) => Some(error),
            Self::Manifest(_) => None,
        }
    }
}

impl From<std::io::Error> for StateError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StateError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<SegmentError> for StateError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}

impl From<AttributesError> for StateError {
    fn from(error: AttributesError) -> Self {
        Self::Attributes(error)
    }
}

impl From<RulesError> for StateError {
    fn from(error: RulesError) -> Self {
        Self::Rules(error)
    }
}

impl From<RankingError> for StateError {
    fn from(error: RankingError) -> Self {
        Self::Ranking(error)
    }
}

impl AppState {
    /// Opens the index at `index_dir`, streams the document store at
    /// `store_dir` into memory and loads the parsed eligibility rules from
    /// `rules_dir`.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] when the manifest, a segment, the attributes,
    /// the document store or the rules file is missing or inconsistent.
    pub fn load(
        index_dir: impl AsRef<Path>,
        store_dir: impl AsRef<Path>,
        rules_dir: impl AsRef<Path>,
    ) -> Result<Self, StateError> {
        let index_dir = index_dir.as_ref().to_path_buf();
        let ranking = RankingConfig::load(&index_dir)?;
        Self::load_with_ranking(index_dir, store_dir, rules_dir, ranking)
    }

    /// Like [`AppState::load`], with field weights supplied by the caller
    /// instead of resolved from `ranking.json` and the environment.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] when the manifest, a segment, the attributes,
    /// the document store or the rules file is missing or inconsistent.
    pub fn load_with_ranking(
        index_dir: impl AsRef<Path>,
        store_dir: impl AsRef<Path>,
        rules_dir: impl AsRef<Path>,
        ranking: RankingConfig,
    ) -> Result<Self, StateError> {
        let index_dir = index_dir.as_ref().to_path_buf();
        let store_dir = store_dir.as_ref();
        let rules_dir = rules_dir.as_ref().to_path_buf();

        let manifest = parse_manifest(&fs::read_to_string(index_dir.join(INDEX_MANIFEST_FILE))?);
        let index_version = manifest
            .get("index_version")
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned());

        let mut segment_dirs: Vec<PathBuf> = fs::read_dir(index_dir.join(SEGMENTS_DIR))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        segment_dirs.sort();
        let segments = segment_dirs
            .iter()
            .map(SegmentReader::open)
            .collect::<Result<Vec<_>, _>>()?;

        let DocumentStore {
            docs,
            raw_docs,
            doc_lengths,
            field_lengths,
            field_totals,
            field_doc_counts,
            snapshot_date,
        } = load_documents(store_dir)?;
        let doc_count = u32::try_from(docs.len())
            .map_err(|_| StateError::Manifest("document store exceeds u32 ids".to_owned()))?;

        if let Some(expected) = manifest
            .get("doc_count")
            .and_then(|value| value.parse::<u64>().ok())
            && expected != u64::from(doc_count)
        {
            return Err(StateError::Manifest(format!(
                "document store has {doc_count} records, manifest says {expected}"
            )));
        }

        let attributes = Attributes::open(&index_dir)?;
        if attributes.doc_count() != doc_count {
            return Err(StateError::Manifest(format!(
                "attributes cover {} documents, store has {doc_count}",
                attributes.doc_count()
            )));
        }

        let mut doc_ids = HashMap::with_capacity(docs.len());
        for (id, meta) in docs.iter().enumerate() {
            let id = u32::try_from(id)
                .map_err(|_| StateError::Manifest("document store exceeds u32 ids".to_owned()))?;
            doc_ids.insert(meta.nct_id.clone(), id);
        }

        let total_length: u64 = doc_lengths.iter().map(|&length| u64::from(length)).sum();
        #[allow(clippy::cast_precision_loss)] // 9k documents and ~5M tokens stay exact in f32.
        let avgdl = if docs.is_empty() {
            0.0
        } else {
            total_length as f32 / docs.len() as f32
        };

        // Average over the documents that carry the field, matching the
        // engine's `InMemoryIndex::average_field_length`.
        #[allow(clippy::cast_precision_loss)] // Field token counts stay exact in f32.
        let field_avgdl: [f32; FIELD_COUNT] = std::array::from_fn(|field| {
            let count = field_doc_counts[field];
            if count == 0 {
                0.0
            } else {
                field_totals[field] as f32 / count as f32
            }
        });

        let term_count = manifest
            .get("term_count")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or_else(|| segments.iter().map(SegmentReader::term_count).sum());

        let rules = rules::load_rules(&rules_dir.join(rules::RULES_FILE))?;

        let metrics = Arc::new(Metrics::new(index_version.clone()));

        Ok(Self {
            index_dir,
            rules_dir,
            rules,
            segments,
            docs,
            raw_docs,
            doc_ids,
            doc_lengths,
            avgdl,
            field_lengths,
            field_avgdl,
            ranking,
            attributes,
            index_version,
            snapshot_date,
            term_count,
            metrics,
            cache: Mutex::new(HashMap::new()),
        })
    }

    /// Number of documents in the store.
    #[must_use]
    pub fn document_count(&self) -> usize {
        self.docs.len()
    }

    /// Short metadata of `nct_id`.
    #[must_use]
    pub fn trial_meta(&self, nct_id: &str) -> Option<&TrialMeta> {
        let id = self.doc_ids.get(nct_id)?;
        self.docs.get(usize::try_from(*id).ok()?)
    }

    /// Full normalized record of `nct_id`, as stored JSON text.
    #[must_use]
    pub fn record(&self, nct_id: &str) -> Option<&str> {
        let id = self.doc_ids.get(nct_id)?;
        self.raw_docs
            .get(usize::try_from(*id).ok()?)
            .map(String::as_str)
    }

    /// Returns cached results for `key`, if any.
    #[must_use]
    pub fn cache_get(&self, key: &CacheKey) -> Option<Vec<SearchResult>> {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.get(key).cloned()
    }

    /// Stores results under `key`, clearing the cache when it is full.
    pub fn cache_put(&self, key: CacheKey, results: Vec<SearchResult>) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.len() >= CACHE_CAPACITY {
            cache.clear();
        }
        let _ = cache.insert(key, results);
    }

    /// Number of cached result sets (test helper).
    #[cfg(test)]
    pub(crate) fn cache_len(&self) -> usize {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.len()
    }
}

/// In-memory view of the document store.
struct DocumentStore {
    /// Short metadata per document, indexed by document id.
    docs: Vec<TrialMeta>,
    /// Raw JSON line per document, indexed by document id.
    raw_docs: Vec<String>,
    /// Token length per document, summed over every indexed field.
    doc_lengths: Vec<u32>,
    /// Token length per document and field.
    field_lengths: Vec<[u32; FIELD_COUNT]>,
    /// Total tokens per field over the documents carrying it.
    field_totals: [u64; FIELD_COUNT],
    /// Number of documents carrying each field.
    field_doc_counts: [u32; FIELD_COUNT],
    /// Snapshot date of the first record.
    snapshot_date: String,
}

/// Streams `docs.jsonl.zst` into memory.
fn load_documents(store_dir: &Path) -> Result<DocumentStore, StateError> {
    let decoder = zstd::stream::read::Decoder::new(File::open(store_dir.join("docs.jsonl.zst"))?)?;
    let reader = BufReader::new(decoder);

    let mut docs = Vec::new();
    let mut raw_docs = Vec::new();
    let mut doc_lengths = Vec::new();
    let mut field_lengths = Vec::new();
    let mut field_totals = [0_u64; FIELD_COUNT];
    let mut field_doc_counts = [0_u32; FIELD_COUNT];
    let mut snapshot_date = String::new();

    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(&line)?;

        let mut length = 0_u32;
        let mut lengths = [0_u32; FIELD_COUNT];
        for field in Field::ALL {
            let mut field_length = 0_u32;
            if let Some(text) = field.extract(&value) {
                for_each_token(&text, |_| field_length = field_length.saturating_add(1));
            }
            let slot = usize::from(field.id());
            lengths[slot] = field_length;
            length = length.saturating_add(field_length);
            if field_length > 0 {
                field_totals[slot] = field_totals[slot].saturating_add(u64::from(field_length));
                field_doc_counts[slot] = field_doc_counts[slot].saturating_add(1);
            }
        }

        if snapshot_date.is_empty()
            && let Some(date) = value.get("snapshot_date").and_then(Value::as_str)
        {
            date.clone_into(&mut snapshot_date);
        }

        docs.push(TrialMeta {
            nct_id: value
                .get("nct_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            brief_title: string_field(&value, "brief_title"),
            status: string_field(&value, "status"),
            phase: string_field(&value, "phase"),
            conditions: value
                .get("conditions")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |conditions| {
                    conditions
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                }),
            summary: string_field(&value, "summary"),
        });
        raw_docs.push(line);
        doc_lengths.push(length);
        field_lengths.push(lengths);
    }

    Ok(DocumentStore {
        docs,
        raw_docs,
        doc_lengths,
        field_lengths,
        field_totals,
        field_doc_counts,
        snapshot_date,
    })
}

/// Reads a string field, treating null and empty values as absent.
fn string_field(doc: &Value, key: &str) -> Option<String> {
    let value = doc.get(key)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Parses a `key=value` manifest, ignoring blank lines and `#` comments.
fn parse_manifest(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            Some((key.trim().to_owned(), value.trim().to_owned()))
        })
        .collect()
}
