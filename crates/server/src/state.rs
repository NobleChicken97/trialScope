//! Shared server state: the on-disk segments, the document store, the
//! attribute columns, the index manifest, the loaded reranker model and the
//! query cache.
//!
//! Segments and attributes are opened once at startup. The document store
//! (`docs.jsonl.zst`, one JSON record per line, document id = line number) is
//! streamed once at load: short metadata for every trial stays in memory and
//! the raw records go to an on-demand [`RecordStore`], so trial detail and
//! snippets decode one record per request instead of keeping every record
//! resident. Per-document token lengths are recomputed here with the same
//! field extraction and tokenizer the index builder used, since format v1
//! does not store per-document field lengths on disk.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use browspriv_eligibility::RuleSet;
use browspriv_engine::VocabTerm;
use browspriv_engine::rerank::{self, Model};
use browspriv_engine::segment_index::SegmentIndex;
use browspriv_engine::source::DfCache;
use browspriv_indexer::SegmentError;
use browspriv_indexer::attributes::{Attributes, AttributesError};
use browspriv_indexer::fields::{FIELD_COUNT, Field, for_each_token};
use browspriv_indexer::segment_reader::SegmentReader;
use serde_json::Value;

use crate::metrics::Metrics;
use crate::ranking::{RankingConfig, RankingError};
use crate::records::{
    Mode as RecordMode, RecordError, RecordStore, RecordStoreBuilder, STORE_FILE,
};
use crate::rules::{self, RulesError};
use crate::search::{AttributeFilter, GeoFilter, SearchResult, TermExplanation};

/// Default index directory, relative to the working directory.
pub const DEFAULT_INDEX_DIR: &str = "data/indexes/v2";

/// Default reranker model file, relative to the working directory.
pub const DEFAULT_RERANK_MODEL: &str = "data/models/reranker-v2.txt";

/// Environment variable naming the reranker model file.
pub const RERANK_MODEL_ENV: &str = "BROWS_PRIV_RERANK_MODEL";

/// Number of BM25 candidates the reranker rescores when `rerank=on`.
pub const DEFAULT_RERANK_TOP_N: usize = 100;

/// Environment variable overriding [`DEFAULT_RERANK_TOP_N`].
pub const RERANK_TOP_N_ENV: &str = "BROWS_PRIV_RERANK_TOP_N";

/// Default document store directory, relative to the working directory.
pub const DEFAULT_STORE_DIR: &str = "data/parsed/v1";

/// Default parsed-rules directory, relative to the working directory.
pub const DEFAULT_RULES_DIR: &str = "data/eligibility/v3";

/// Index manifest file name written by the checkpoint-5 builder.
pub const INDEX_MANIFEST_FILE: &str = "index.manifest.txt";

/// Subdirectory of the index root that holds one directory per segment.
pub const SEGMENTS_DIR: &str = "segments";

/// Maximum number of cached result sets.
pub const CACHE_CAPACITY: usize = 256;

/// Maximum heap bytes of cached result sets; the oldest entries are evicted
/// first once it would be exceeded.
pub const CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of terms held by the exact document-frequency cache.
///
/// A term costs a boxed string plus a `u32`; 65,536 entries stay in the low
/// megabytes. When full, the cache is cleared as a whole and repopulated on
/// demand (the startup prewarm reinstalls the terms that matter most).
pub const DF_CACHE_ENTRIES: usize = 65_536;

/// Terms prewarmed per segment at startup (stage-2 measurement lever).
pub const DF_PREWARM_PER_SEGMENT: usize = 4_096;

/// Environment variable turning the document-frequency prewarm off
/// (`off`/`0`); any other value (or unset) keeps it on.
pub const DF_PREWARM_ENV: &str = "BROWS_PRIV_DF_PREWARM";

/// Environment variable overriding [`DF_PREWARM_PER_SEGMENT`].
pub const DF_PREWARM_TERMS_ENV: &str = "BROWS_PRIV_DF_PREWARM_TERMS";

/// Terms to prewarm per segment, honouring [`DF_PREWARM_ENV`] and
/// [`DF_PREWARM_TERMS_ENV`].
fn df_prewarm_terms() -> usize {
    if std::env::var(DF_PREWARM_ENV).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    }) {
        return 0;
    }
    std::env::var(DF_PREWARM_TERMS_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(DF_PREWARM_PER_SEGMENT)
}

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
}

/// Key of the query cache: the index version plus the normalized query,
/// requested result count and attribute filter.
///
/// The filter is part of the key because two requests with the same `q` and
/// `k` but different age/sex filters return different result sets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    /// Index version the cached results were computed against.
    pub index_version: String,
    /// Normalized query text (trimmed, collapsed whitespace, lowercased).
    pub query: String,
    /// Requested number of results.
    pub k: usize,
    /// Attribute filter applied to the results, if any.
    pub attribute_filter: Option<AttributeFilter>,
    /// Whether the reranker reordered the results.
    pub rerank: bool,
    /// Effective concept-expansion state of the request.
    pub expand: bool,
    /// Proximity constraint applied to the results, if any. Part of the key
    /// because a radius (and the reference point behind `distance_km`)
    /// changes the returned set for the same query and `k`.
    pub geo: Option<GeoFilter>,
}

impl CacheKey {
    /// Builds a cache key, normalizing the query text.
    #[must_use]
    pub fn new(index_version: &str, query: &str, k: usize) -> Self {
        Self {
            index_version: index_version.to_owned(),
            query: normalize_query(query),
            k,
            attribute_filter: None,
            rerank: false,
            expand: false,
            geo: None,
        }
    }

    /// Adds the attribute filter to the key.
    #[must_use]
    pub fn with_attribute_filter(mut self, attribute_filter: Option<AttributeFilter>) -> Self {
        self.attribute_filter = attribute_filter;
        self
    }

    /// Records whether the reranker reordered the results.
    #[must_use]
    pub fn with_rerank(mut self, rerank: bool) -> Self {
        self.rerank = rerank;
        self
    }

    /// Records the effective concept-expansion state.
    #[must_use]
    pub fn with_expand(mut self, expand: bool) -> Self {
        self.expand = expand;
        self
    }

    /// Records the proximity constraint of the request.
    #[must_use]
    pub fn with_geo(mut self, geo: Option<GeoFilter>) -> Self {
        self.geo = geo;
        self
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
    /// Directory the document store was loaded from; kept so a hot swap can
    /// reopen a new index version against the same store.
    pub store_dir: PathBuf,
    /// Directory the parsed eligibility rules were loaded from.
    pub rules_dir: PathBuf,
    /// Parsed eligibility rules per trial, keyed by NCT id.
    pub rules: HashMap<String, RuleSet>,
    /// Opened segments, sorted by directory name.
    pub segments: Vec<SegmentReader>,
    /// Short metadata per document, indexed by document id.
    pub docs: Vec<TrialMeta>,
    /// On-demand access to the raw JSON record of every document.
    pub records: RecordStore,
    /// NCT id to document id.
    pub doc_ids: HashMap<String, u32>,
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
    /// Loaded reranker model; `None` disables the `rerank=on` search option.
    pub reranker: Option<Arc<Model>>,
    /// Number of BM25 candidates the reranker rescores.
    pub rerank_top_n: usize,
    /// Index version from the manifest.
    pub index_version: String,
    /// Snapshot date of the registry data.
    pub snapshot_date: String,
    /// Number of dictionary entries, summed over segments.
    pub term_count: usize,
    /// Per-instance metrics registry served at `/metrics`.
    pub metrics: Arc<Metrics>,
    /// Exact global document frequencies, per index version.
    ///
    /// The segment dictionary stores per-field document frequencies only;
    /// BM25 IDF needs the union over fields. The cache computes it once per
    /// term and lives exactly as long as this index version, so a swap gets a
    /// fresh one. It holds public index terms only, in memory, and is never
    /// logged.
    pub df_cache: DfCache,
    /// Spell-correction vocabulary, built lazily once per index generation.
    ///
    /// A hot swap installs a whole new `AppState` (see [`crate::swap`]), so
    /// the fresh `OnceLock` rebuilds the vocabulary for the new index on
    /// the first zero-result query; a rollback reuses the retained
    /// generation, vocabulary included. See [`crate::spell`].
    spell_vocab_cache: OnceLock<Vec<VocabTerm>>,
    /// Query result cache, tied to the index version through [`CacheKey`].
    cache: Mutex<QueryCache>,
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
            .field("records", &self.records)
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
    /// The record store could not be built or read.
    Record(RecordError),
    /// The parsed eligibility rules could not be loaded.
    Rules(RulesError),
    /// The BM25F field weights are invalid.
    Ranking(RankingError),
    /// The manifest is missing a value or disagrees with the data on disk.
    Manifest(String),
    /// The segment view over the index is inconsistent.
    Source(String),
}

impl fmt::Display for StateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "io error: {error}"),
            Self::Json(error) => write!(formatter, "document store JSON error: {error}"),
            Self::Segment(error) => write!(formatter, "segment error: {error}"),
            Self::Attributes(error) => write!(formatter, "attributes error: {error}"),
            Self::Record(error) => write!(formatter, "record error: {error}"),
            Self::Rules(error) => write!(formatter, "rules error: {error}"),
            Self::Ranking(error) => write!(formatter, "ranking error: {error}"),
            Self::Manifest(message) => write!(formatter, "manifest error: {message}"),
            Self::Source(message) => write!(formatter, "index source error: {message}"),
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
            Self::Record(error) => Some(error),
            Self::Rules(error) => Some(error),
            Self::Ranking(error) => Some(error),
            Self::Manifest(_) | Self::Source(_) => None,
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

impl From<RecordError> for StateError {
    fn from(error: RecordError) -> Self {
        Self::Record(error)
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
        let mut state = Self::load_with_ranking(index_dir, store_dir, rules_dir, ranking)?;
        state.rerank_top_n = rerank_top_n_from_env();
        state.reranker = load_reranker_from_env(state.rerank_top_n);
        Ok(state)
    }

    /// Attaches a reranker model (or removes it), for tests and embedders
    /// that load the model themselves.
    #[must_use]
    pub fn with_reranker(mut self, reranker: Option<Arc<Model>>) -> Self {
        self.reranker = reranker;
        self
    }

    /// Like [`AppState::load`], with field weights supplied by the caller
    /// instead of resolved from `ranking.json` and the environment.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] when the manifest, a segment, the attributes,
    /// the document store or the rules file is missing or inconsistent.
    #[allow(clippy::too_many_lines)] // One linear load sequence; splitting it hides the order.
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
            records,
            field_lengths,
            field_totals,
            field_doc_counts,
            snapshot_date,
            doc_count: stored_docs,
        } = load_documents(store_dir)?;
        let doc_count = u32::try_from(stored_docs)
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

        // Exact global document frequencies, per index version. The source is
        // constructed once here as well as per request: it validates that the
        // segments and the field-length table describe the same collection, so
        // an inconsistent index fails at startup, not on the first query.
        let df_cache = DfCache::new(DF_CACHE_ENTRIES);
        let source = SegmentIndex::new(&segments, &field_lengths, &field_avgdl, &df_cache)
            .map_err(|error| StateError::Source(format!("{error}")))?;
        let prewarm_terms = df_prewarm_terms();
        if prewarm_terms > 0 {
            // The prewarm computes the highest-volume terms now so the first
            // query after a swap does not pay their union scans, and touches
            // their posting pages, which every query is likely to need.
            let started = std::time::Instant::now();
            let prewarmed = source.prewarm(prewarm_terms);
            eprintln!(
                "df prewarm: {} terms, {} postings, {} ms, {} entries cached",
                prewarmed.terms,
                prewarmed.postings,
                started.elapsed().as_millis(),
                df_cache.len()
            );
        }
        drop(source);

        let term_count = manifest
            .get("term_count")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or_else(|| segments.iter().map(SegmentReader::term_count).sum());

        let rules = rules::load_rules(&rules_dir.join(rules::RULES_FILE))?;

        let metrics = Arc::new(Metrics::new(index_version.clone()));

        Ok(Self {
            index_dir,
            store_dir: store_dir.to_path_buf(),
            rules_dir,
            rules,
            segments,
            docs,
            records,
            doc_ids,
            field_lengths,
            field_avgdl,
            ranking,
            attributes,
            reranker: None,
            rerank_top_n: DEFAULT_RERANK_TOP_N,
            index_version,
            snapshot_date,
            term_count,
            metrics,
            df_cache,
            spell_vocab_cache: OnceLock::new(),
            cache: Mutex::new(QueryCache::new(CACHE_MAX_BYTES)),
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
    ///
    /// # Errors
    ///
    /// Returns [`RecordError`] when the record cannot be read back.
    pub fn record(&self, nct_id: &str) -> Result<Option<String>, RecordError> {
        let Some(&id) = self.doc_ids.get(nct_id) else {
            return Ok(None);
        };
        self.records.get(id)
    }

    /// Full normalized record of document `doc_id`, as stored JSON text.
    ///
    /// # Errors
    ///
    /// Returns [`RecordError`] when the record cannot be read back.
    pub fn record_by_id(&self, doc_id: u32) -> Result<Option<String>, RecordError> {
        self.records.get(doc_id)
    }

    /// Returns cached results for `key`, if any.
    #[must_use]
    pub fn cache_get(&self, key: &CacheKey) -> Option<Arc<Vec<SearchResult>>> {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.get(key)
    }

    /// Stores results under `key`, evicting the oldest entries over budget.
    pub fn cache_put(&self, key: CacheKey, results: Arc<Vec<SearchResult>>) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.put(key, results);
    }

    /// The spell-correction vocabulary for this index generation, built on
    /// first use and then cached for the life of this state (see
    /// [`crate::spell`]).
    #[must_use]
    pub fn spell_vocab(&self) -> &Vec<VocabTerm> {
        self.spell_vocab_cache
            .get_or_init(|| crate::spell::build_vocab(self))
    }

    /// Number of cached result sets (test helper).
    #[cfg(test)]
    pub(crate) fn cache_len(&self) -> usize {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.len()
    }
}

/// Top-N rerank pool from `BROWS_PRIV_RERANK_TOP_N`, default
/// [`DEFAULT_RERANK_TOP_N`]; zero and unparsable values fall back to the
/// default.
fn rerank_top_n_from_env() -> usize {
    std::env::var(RERANK_TOP_N_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|&value| value > 0)
        .unwrap_or(DEFAULT_RERANK_TOP_N)
}

/// Loads the reranker model named by `BROWS_PRIV_RERANK_MODEL` (default
/// [`DEFAULT_RERANK_MODEL`]) for rescoring the top `top_n` candidates.
///
/// A missing model disables reranking with a warning instead of failing the
/// server: the search endpoint keeps serving BM25 results. A model that is
/// present but unreadable, malformed or trained on a different feature set is
/// also disabled, with the reason printed.
fn load_reranker_from_env(top_n: usize) -> Option<Arc<Model>> {
    let path = std::env::var_os(RERANK_MODEL_ENV)
        .map_or_else(|| PathBuf::from(DEFAULT_RERANK_MODEL), PathBuf::from);
    if !path.exists() {
        eprintln!(
            "warning: reranker model {} not found; reranking disabled",
            path.display()
        );
        return None;
    }
    match load_reranker(&path) {
        Ok(model) => {
            println!(
                "reranker: {} trees from {} (rescores the top {top_n} candidates)",
                model.tree_count(),
                path.display()
            );
            Some(Arc::new(model))
        }
        Err(error) => {
            eprintln!(
                "warning: reranker model {} disabled: {error}",
                path.display()
            );
            None
        }
    }
}

/// Reads and validates one reranker model file.
///
/// The feature-name manifest next to the model is checked when it exists, and
/// the model must follow the [`rerank::FEATURES`] serving contract.
fn load_reranker(path: &Path) -> Result<Model, String> {
    let text =
        fs::read_to_string(path).map_err(|error| format!("cannot read the model: {error}"))?;
    let model = Model::parse(&text).map_err(|error| error.to_string())?;
    if !rerank::is_features_contract(model.feature_names()) {
        return Err(format!(
            "model features {:?} do not match the serving contract {:?}",
            model.feature_names(),
            rerank::FEATURES
        ));
    }
    let manifest = manifest_path(path);
    if manifest.exists() {
        let text = fs::read_to_string(&manifest)
            .map_err(|error| format!("cannot read {}: {error}", manifest.display()))?;
        model
            .check_manifest(&text)
            .map_err(|error| error.to_string())?;
    }
    Ok(model)
}

/// Manifest file that accompanies a model file: `name.txt` becomes
/// `name.manifest.json`.
fn manifest_path(model: &Path) -> PathBuf {
    let mut name = model.file_stem().unwrap_or_default().to_os_string();
    name.push(".manifest.json");
    model.with_file_name(name)
}

/// Byte- and entry-bounded query result cache.
///
/// Result sets dominate the server's memory: a few hundred cached searches
/// over full trial titles held hundreds of MiB. Entries are shared with the
/// request that produced them ([`Arc`]) and evicted oldest-first once
/// [`CACHE_MAX_BYTES`] or [`CACHE_CAPACITY`] would be exceeded.
struct QueryCache {
    /// Cached result sets by key.
    entries: HashMap<CacheKey, Arc<Vec<SearchResult>>>,
    /// Keys in insertion order, oldest first.
    order: VecDeque<CacheKey>,
    /// Approximate heap bytes held by the values.
    bytes: usize,
    /// Maximum heap bytes of the values.
    max_bytes: usize,
}

impl QueryCache {
    /// An empty cache bounded to `max_bytes` of results.
    fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_bytes,
        }
    }

    /// Cached results of `key`.
    fn get(&self, key: &CacheKey) -> Option<Arc<Vec<SearchResult>>> {
        self.entries.get(key).map(Arc::clone)
    }

    /// Inserts `results`, evicting the oldest entries first when over budget.
    fn put(&mut self, key: CacheKey, results: Arc<Vec<SearchResult>>) {
        let bytes = result_set_bytes(&results);
        if bytes > self.max_bytes {
            // A single oversized result set would evict everything and still
            // not fit; never cache it.
            return;
        }
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(result_set_bytes(&previous));
        }
        if let Some(position) = self.order.iter().position(|candidate| candidate == &key) {
            let _ = self.order.remove(position);
        }
        while self.bytes + bytes > self.max_bytes || self.entries.len() >= CACHE_CAPACITY {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(result_set_bytes(&evicted));
            }
        }
        self.bytes += bytes;
        self.order.push_back(key.clone());
        let _ = self.entries.insert(key, results);
    }

    /// Number of cached result sets.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Approximate heap bytes held by one cached result set.
fn result_set_bytes(results: &[SearchResult]) -> usize {
    let mut total = std::mem::size_of_val(results);
    for result in results {
        total += result.nct_id.capacity() + result.title.capacity() + result.snippet.capacity();
        total += result.status.as_ref().map_or(0, String::capacity);
        total += result.phase.as_ref().map_or(0, String::capacity);
        total += result.conditions.capacity() * std::mem::size_of::<String>();
        total += result
            .conditions
            .iter()
            .map(String::capacity)
            .sum::<usize>();
        total += result.explanation.terms.capacity() * std::mem::size_of::<TermExplanation>();
        for term in &result.explanation.terms {
            total += term.term.capacity() + term.field.capacity();
        }
        if let Some(brief) = &result.brief {
            total += brief.retained_bytes();
        }
        if let Some(reranker) = &result.explanation.reranker {
            total += reranker.top_features.capacity()
                * std::mem::size_of::<crate::search::RerankerFeature>();
            for feature in &reranker.top_features {
                total += feature.name.capacity();
            }
        }
    }
    total
}

/// In-memory view of the document store.
struct DocumentStore {
    /// Short metadata per document, indexed by document id.
    docs: Vec<TrialMeta>,
    /// On-demand access to the raw records.
    records: RecordStore,
    /// Token length per document and field.
    field_lengths: Vec<[u32; FIELD_COUNT]>,
    /// Total tokens per field over the documents carrying it.
    field_totals: [u64; FIELD_COUNT],
    /// Number of documents carrying each field.
    field_doc_counts: [u32; FIELD_COUNT],
    /// Snapshot date of the first record.
    snapshot_date: String,
    /// Number of records read from the store.
    doc_count: usize,
}

/// Streams `docs.jsonl.zst` once: short metadata stays in memory, the raw
/// records go to the on-demand [`RecordStore`].
fn load_documents(store_dir: &Path) -> Result<DocumentStore, StateError> {
    let decoder = zstd::stream::read::Decoder::new(File::open(store_dir.join(STORE_FILE))?)?;
    let reader = BufReader::new(decoder);

    let mut docs: Vec<TrialMeta> = Vec::new();
    let mode = RecordMode::from_env();
    let mut builder = match RecordStoreBuilder::new(store_dir, mode) {
        Ok(builder) => builder,
        // A host without writable temporary space still serves: the stream
        // backend trades detail latency for no sidecar disk.
        Err(error) if mode == RecordMode::Indexed => {
            eprintln!(
                "warning: cannot create the record sidecar, falling back to stream mode: {error}"
            );
            RecordStoreBuilder::new(store_dir, RecordMode::Stream)?
        }
        Err(error) => return Err(error.into()),
    };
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

        let mut lengths = [0_u32; FIELD_COUNT];
        for field in Field::ALL {
            let mut field_length = 0_u32;
            if let Some(text) = field.extract(&value) {
                for_each_token(&text, |_| field_length = field_length.saturating_add(1));
            }
            let slot = usize::from(field.id());
            lengths[slot] = field_length;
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
        });
        builder.push(&line)?;
        field_lengths.push(lengths);
    }

    let doc_count = docs.len();
    Ok(DocumentStore {
        docs,
        records: builder.finish()?,
        field_lengths,
        field_totals,
        field_doc_counts,
        snapshot_date,
        doc_count,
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

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write as _;
    use std::panic::AssertUnwindSafe;
    use std::sync::Arc;

    use super::{AppState, CacheKey, QueryCache, StateError, result_set_bytes};
    use crate::fixtures::{state_from_docs, tiny_docs};
    use crate::ranking::RankingConfig;
    use crate::search::{Explanation, SearchResult};

    /// One minimal result with a fixed payload.
    fn result(id: &str) -> SearchResult {
        SearchResult {
            nct_id: id.to_owned(),
            title: String::new(),
            status: None,
            phase: None,
            conditions: Vec::new(),
            snippet: String::new(),
            brief: None,
            score: 0.0,
            distance_km: None,
            explanation: Explanation::default(),
        }
    }

    /// Cache key of `query`.
    fn key(query: &str) -> CacheKey {
        CacheKey {
            index_version: "test".to_owned(),
            query: query.to_owned(),
            k: 10,
            attribute_filter: None,
            rerank: false,
            expand: false,
            geo: None,
        }
    }

    #[test]
    fn cache_evicts_the_oldest_entries_when_over_budget() {
        let entry = Arc::new(vec![result("NCT00000001")]);
        let entry_bytes = result_set_bytes(&entry);
        let mut cache = QueryCache::new(entry_bytes * 2);
        for query in ["first", "second", "third"] {
            cache.put(key(query), Arc::clone(&entry));
        }
        assert_eq!(cache.len(), 2);
        assert!(cache.get(&key("first")).is_none(), "oldest entry evicted");
        assert!(cache.get(&key("second")).is_some());
        assert!(cache.get(&key("third")).is_some());
    }

    #[test]
    fn replacing_a_key_keeps_the_byte_count_honest() {
        let entry = Arc::new(vec![result("NCT00000001")]);
        let entry_bytes = result_set_bytes(&entry);
        let mut cache = QueryCache::new(entry_bytes * 2);
        cache.put(key("same"), Arc::clone(&entry));
        cache.put(key("same"), Arc::clone(&entry));
        cache.put(key("other"), Arc::clone(&entry));
        assert_eq!(cache.len(), 2, "the replaced entry must not count twice");
    }

    /// Writes `bytes` as one zstd frame at `path`.
    fn write_zstd(path: &std::path::Path, bytes: &[u8]) {
        let mut encoder =
            zstd::stream::write::Encoder::new(File::create(path).expect("data file"), 3)
                .expect("zstd encoder");
        encoder.write_all(bytes).expect("data written");
        encoder.finish().expect("zstd finish");
    }

    /// Loads the fixture index at `dir`, turning any panic into a test failure
    /// with a readable message.
    fn load_without_panic(dir: &std::path::Path) -> Result<AppState, StateError> {
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            AppState::load_with_ranking(
                dir.join("index"),
                dir.join("store"),
                dir.join("rules"),
                RankingConfig::default(),
            )
        }))
        .expect("the state loader must not panic")
    }

    #[test]
    fn document_store_round_trips_through_the_loader() {
        let docs = tiny_docs();
        let (dir, state) = state_from_docs(&docs);
        assert_eq!(state.document_count(), docs.len());
        assert_eq!(state.snapshot_date, "2026-12-06");
        for (id, doc) in docs.iter().enumerate() {
            let nct = doc["nct_id"].as_str().expect("nct id");
            let meta = state.trial_meta(nct).expect("indexed trial");
            assert_eq!(
                meta.brief_title.as_deref(),
                doc["brief_title"].as_str(),
                "{nct}"
            );
            let conditions: Vec<String> = doc["conditions"]
                .as_array()
                .expect("conditions")
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect();
            assert_eq!(meta.conditions, conditions, "{nct}");
            let raw = state.record(nct).expect("record readable").expect("record");
            let record: serde_json::Value = serde_json::from_str(&raw).expect("record JSON");
            assert_eq!(&record, doc, "{nct}");
            assert_eq!(
                state.doc_ids.get(nct),
                Some(&u32::try_from(id).expect("fits")),
                "{nct}"
            );
        }
        assert!(state.trial_meta("NCT99999999").is_none());
        assert!(state.record("NCT99999999").expect("absent").is_none());
        assert!(state.record_by_id(u32::MAX).expect("absent").is_none());

        // The companion NCT map decodes to the same document ids.
        let path = dir.path().join("store").join("nct_index.json.zst");
        let decoder = zstd::stream::read::Decoder::new(File::open(path).expect("nct index"))
            .expect("zstd frame");
        let map: std::collections::BTreeMap<String, usize> =
            serde_json::from_reader(decoder).expect("nct map");
        let expected: std::collections::BTreeMap<String, usize> = docs
            .iter()
            .enumerate()
            .map(|(id, doc)| (doc["nct_id"].as_str().expect("nct id").to_owned(), id))
            .collect();
        assert_eq!(map, expected);
        for (nct, id) in &map {
            assert_eq!(
                state.doc_ids.get(nct.as_str()),
                Some(&u32::try_from(*id).expect("fits")),
                "{nct}"
            );
        }
    }

    #[test]
    fn corrupt_document_store_errors_instead_of_panicking() {
        let (dir, _state) = state_from_docs(&tiny_docs());
        let docs_path = dir.path().join("store").join(super::STORE_FILE);
        let original = std::fs::read(&docs_path).expect("read store");

        // Not a zstd frame at all.
        std::fs::write(&docs_path, b"definitely not a zstd frame").expect("write garbage");
        assert!(matches!(
            load_without_panic(dir.path()),
            Err(StateError::Io(_))
        ));

        // A valid zstd frame whose content is not JSON.
        write_zstd(&docs_path, b"{not json}\n");
        assert!(matches!(
            load_without_panic(dir.path()),
            Err(StateError::Json(_))
        ));

        // A valid zstd frame with malformed UTF-8.
        write_zstd(&docs_path, &[0xFF, 0xFE, b'\n']);
        assert!(matches!(
            load_without_panic(dir.path()),
            Err(StateError::Io(_))
        ));

        // A truncated frame.
        std::fs::write(&docs_path, &original[..original.len() / 2]).expect("write truncated");
        assert!(matches!(
            load_without_panic(dir.path()),
            Err(StateError::Io(_))
        ));

        // The untouched store still loads.
        std::fs::write(&docs_path, &original).expect("restore store");
        assert!(load_without_panic(dir.path()).is_ok());
    }
}

/// Heap-budget test for the document store: loading a 50k-record store must
/// not retain the records in memory.
///
/// A thread-local counting allocator measures the live heap of the loading
/// thread only, so tests running in parallel cannot pollute the number.
#[cfg(test)]
mod memory_budget {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::fs::File;
    use std::io::Write as _;

    use super::{STORE_FILE, load_documents};

    /// Documented bound for the in-memory footprint of a loaded document
    /// store: 500 bytes per document (metadata strings, the field-length
    /// rows, the record offset table and allocator slack). A design that
    /// keeps the raw records resident needs the record text plus a `String`
    /// header per document on top, so this bound fails loudly on a
    /// regression.
    const BYTES_PER_DOCUMENT: usize = 500;

    /// Number of synthetic documents in the budget test.
    const DOCUMENTS: usize = 50_000;

    thread_local! {
        /// Whether this thread's allocations are counted.
        static ENABLED: Cell<bool> = const { Cell::new(false) };
        /// Live bytes on this thread.
        static LIVE: Cell<isize> = const { Cell::new(0) };
        /// Highest live-bytes value seen while enabled.
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    /// Counts the allocations of enabled threads.
    struct CountingAllocator;

    // SAFETY: every method forwards to `System`, the allocator the process
    // would use anyway; the counters only observe the requested layout.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: called with the caller's layout; System upholds its contract.
            let pointer = unsafe { System.alloc(layout) };
            if !pointer.is_null() {
                record(isize::try_from(layout.size()).unwrap_or(isize::MAX));
            }
            pointer
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            record(-isize::try_from(layout.size()).unwrap_or(isize::MAX));
            // SAFETY: the pointer came from System.alloc with the same layout.
            unsafe { System.dealloc(pointer, layout) };
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    /// Adds `delta` to the live counter when the current thread is enabled.
    fn record(delta: isize) {
        // `try_with` keeps the allocator quiet during thread teardown.
        let _ = ENABLED.try_with(|enabled| {
            if enabled.get() {
                LIVE.with(|live| {
                    let next = live.get().saturating_add(delta);
                    live.set(next);
                    PEAK.with(|peak| peak.set(peak.get().max(next)));
                });
            }
        });
    }

    /// Runs `body` with allocation counting on this thread and returns the
    /// peak live bytes it reached.
    fn measure(body: impl FnOnce()) -> usize {
        LIVE.with(|live| live.set(0));
        PEAK.with(|peak| peak.set(0));
        ENABLED.with(|enabled| enabled.set(true));
        body();
        ENABLED.with(|enabled| enabled.set(false));
        usize::try_from(PEAK.with(Cell::get)).unwrap_or(usize::MAX)
    }

    /// One representative synthetic record of about 500 bytes.
    fn synthetic_record(id: usize) -> String {
        format!(
            "{{\"nct_id\":\"NCT{id:08}\",\"brief_title\":\"A phase 2 study of metformin in type 2 diabetes number {id}\",\"status\":\"RECRUITING\",\"phase\":\"PHASE2\",\"conditions\":[\"Type 2 Diabetes\",\"Metabolic disorder\"],\"summary\":\"A randomized study evaluating glycaemic control in adults with type 2 diabetes over twelve weeks number {id}.\",\"countries\":[\"United States\"],\"snapshot_date\":\"2026-12-06\"}}"
        )
    }

    #[test]
    fn a_50k_document_store_stays_within_the_memory_budget() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut encoder = zstd::stream::write::Encoder::new(
            File::create(dir.path().join(STORE_FILE)).expect("store file"),
            3,
        )
        .expect("zstd encoder");
        for id in 0..DOCUMENTS {
            writeln!(encoder, "{}", synthetic_record(id)).expect("record written");
        }
        encoder.finish().expect("zstd finish");

        let mut store = None;
        let peak = measure(|| {
            store = Some(load_documents(dir.path()).expect("document store"));
        });
        let store = store.expect("store loaded");

        assert_eq!(store.doc_count, DOCUMENTS);
        assert_eq!(store.docs.len(), DOCUMENTS);
        assert_eq!(store.records.len(), DOCUMENTS);
        let bound = BYTES_PER_DOCUMENT * DOCUMENTS;
        println!(
            "50k document store peak heap: {peak} bytes ({} per document, bound {BYTES_PER_DOCUMENT})",
            peak / DOCUMENTS
        );
        assert!(
            peak < bound,
            "document store peaked at {peak} bytes, over the {bound}-byte budget"
        );
        // The raw records are not retained: the offset table is the only
        // per-document record cost.
        assert!(store.records.retained_bytes() < 16 * DOCUMENTS + 4096);
    }
}
