//! Hot index swap: one process serves successive immutable index versions.
//!
//! The active version lives behind `RwLock<Arc<AppState>>`. A request clones
//! the `Arc` once (the lock is held for that clone only) and keeps that
//! snapshot for its whole lifetime, so a swap never changes the index under an
//! in-flight request: the old generation stays mapped until the last request
//! holding it finishes and drops its `Arc`.
//!
//! A swap resolves a pointer file (`data/indexes/CURRENT` containing a version
//! name) to a version directory, loads the whole new state, and only after it
//! is validated takes the write lock and replaces the `Arc`. Any load error
//! returns early and leaves the old index serving. Rollback is the same
//! operation with the pointer repointed at the previous version.
//!
//! The query cache lives inside each [`AppState`] and is keyed by index
//! version ([`crate::state::CacheKey`]): a swap installs a fresh, empty cache
//! and the old one is released with the old generation, so no stale result can
//! be served across versions.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Instant;

use crate::metrics::Metrics;
use crate::state::{AppState, StateError};

/// Environment variable holding the admin token for `POST /admin/reload`.
pub const ADMIN_TOKEN_ENV: &str = "BROWS_PRIV_ADMIN_TOKEN";

/// Environment variable holding the index pointer file.
pub const INDEX_POINTER_ENV: &str = "BROWS_PRIV_INDEX_POINTER";

/// Outcome of one successful swap.
#[derive(Debug, Clone)]
pub struct SwapOutcome {
    /// Version that was serving before the swap.
    pub previous_version: String,
    /// Version that is serving now.
    pub index_version: String,
    /// Directory the new version was opened from.
    pub index_dir: PathBuf,
    /// Monotonic swap counter: 1 after the first swap.
    pub generation: u64,
    /// Time spent resolving, loading and swapping, in milliseconds.
    pub took_ms: u64,
}

/// Resolves a pointer file to the version directory it names.
///
/// The file content is trimmed first. An absolute path is used as is; a
/// relative one is resolved against the pointer file's directory, so a
/// pointer at `data/indexes/CURRENT` containing `v2` names
/// `data/indexes/v2`.
///
/// # Errors
///
/// Returns [`StateError::Io`] when the pointer or the named directory cannot
/// be read, and [`StateError::Manifest`] when the pointer is empty or names
/// something that is not a directory.
pub fn resolve_pointer(pointer: &Path) -> Result<PathBuf, StateError> {
    let text = fs::read_to_string(pointer)?;
    let name = text.trim();
    if name.is_empty() {
        return Err(StateError::Manifest(format!(
            "index pointer {} is empty",
            pointer.display()
        )));
    }
    let named = Path::new(name);
    let index_dir = if named.is_absolute() {
        named.to_path_buf()
    } else {
        pointer
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(named)
    };
    if !index_dir.is_dir() {
        return Err(StateError::Manifest(format!(
            "index pointer {} names {}, which is not a directory",
            pointer.display(),
            index_dir.display()
        )));
    }
    Ok(index_dir)
}

/// Process-wide serving state: the active index generation plus everything
/// that must outlive a swap (metrics, pointer, admin token).
pub struct ServerState {
    /// Active index generation, replaced atomically by [`Self::reload`].
    active: RwLock<Arc<AppState>>,
    /// Metrics registry shared by every generation, so counters survive swaps.
    metrics: Arc<Metrics>,
    /// Pointer file whose content names the version directory to serve.
    pointer: Option<PathBuf>,
    /// Document store directory, reopened for each new index version.
    store_dir: PathBuf,
    /// Parsed eligibility rules directory, reloaded with each version.
    rules_dir: PathBuf,
    /// Admin token for `POST /admin/reload`; `None` disables the endpoint.
    admin_token: Option<String>,
    /// Successfully completed swaps.
    generation: AtomicU64,
    /// Serializes concurrent reloads so the last one wins deterministically.
    reload_lock: Mutex<()>,
}

impl ServerState {
    /// Wraps one loaded index generation as the active version.
    #[must_use]
    pub fn new(
        state: Arc<AppState>,
        pointer: Option<PathBuf>,
        admin_token: Option<String>,
    ) -> Self {
        let metrics = Arc::clone(&state.metrics);
        let store_dir = state.store_dir.clone();
        let rules_dir = state.rules_dir.clone();
        Self {
            active: RwLock::new(state),
            metrics,
            pointer,
            store_dir,
            rules_dir,
            admin_token,
            generation: AtomicU64::new(0),
            reload_lock: Mutex::new(()),
        }
    }

    /// Clone of the serving index generation.
    ///
    /// Requests hold this `Arc` for their whole lifetime, so a concurrent swap
    /// cannot pull the index out from under them.
    #[must_use]
    pub fn active(&self) -> Arc<AppState> {
        let active = self.active.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&active)
    }

    /// Index version currently served.
    #[must_use]
    pub fn index_version(&self) -> String {
        self.active().index_version.clone()
    }

    /// Metrics registry shared across generations.
    #[must_use]
    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }

    /// Pointer file, when one is configured.
    #[must_use]
    pub fn pointer(&self) -> Option<&Path> {
        self.pointer.as_deref()
    }

    /// Admin token, when `POST /admin/reload` is enabled.
    #[must_use]
    pub fn admin_token(&self) -> Option<&str> {
        self.admin_token.as_deref()
    }

    /// Number of completed swaps.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Loads the version the pointer names and atomically makes it active.
    ///
    /// The new generation is fully loaded and validated before the write lock
    /// is taken, so readers are never blocked on I/O. On any error the active
    /// generation is untouched and keeps serving. The old generation is
    /// released only when its last in-flight `Arc` drops, so its mapped
    /// segments are never closed while a request still reads them.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] when no pointer is configured or the pointed-to
    /// version cannot be loaded (missing directory, bad manifest, segment or
    /// attribute mismatch, unreadable store or rules).
    pub fn reload(&self) -> Result<SwapOutcome, StateError> {
        let started = Instant::now();
        let _reload = self
            .reload_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let pointer = self.pointer.as_ref().ok_or_else(|| {
            StateError::Manifest(format!(
                "no index pointer configured (--pointer / {INDEX_POINTER_ENV})"
            ))
        })?;
        let index_dir = resolve_pointer(pointer)?;
        let mut next = AppState::load(&index_dir, &self.store_dir, &self.rules_dir)?;
        // Keep the process-wide registry: counters survive the swap and the
        // `index_version` gauge follows the new generation.
        next.metrics = Arc::clone(&self.metrics);
        let index_version = next.index_version.clone();

        let mut active = self.active.write().unwrap_or_else(PoisonError::into_inner);
        let previous = Arc::clone(&active);
        *active = Arc::new(next);
        drop(active);
        self.metrics.set_index_version(index_version.clone());

        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(SwapOutcome {
            previous_version: previous.index_version.clone(),
            index_version,
            index_dir,
            generation,
            took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Weak};
    use std::time::Duration;

    use super::ServerState;
    use crate::fixtures::{swap_fixture, test_state};
    use crate::state::CacheKey;

    /// Searches `state` for a query the fixture answers, returning the hit count.
    fn search(state: &crate::state::AppState) -> usize {
        crate::search::search(state, "breast cancer", 10)
            .expect("search")
            .len()
    }

    #[test]
    fn swap_serves_the_new_version_and_keeps_the_old_generation_alive() {
        let (_dir, shared, pointer) = swap_fixture();
        let old = shared.active();
        assert_eq!(old.index_version, "A");
        assert!(search(&old) > 0);

        fs::write(&pointer, "vB\n").expect("pointer");
        let outcome = shared.reload().expect("swap");
        assert_eq!(outcome.previous_version, "A");
        assert_eq!(outcome.index_version, "B");
        assert_eq!(outcome.generation, 1);
        assert_eq!(shared.index_version(), "B");
        assert_eq!(shared.generation(), 1);

        // The old generation is still mapped and readable while this snapshot
        // holds it; it is released only when the last Arc drops.
        assert_eq!(old.index_version, "A");
        assert!(search(&old) > 0);
        let weak: Weak<crate::state::AppState> = Arc::downgrade(&old);
        drop(old);
        assert!(weak.upgrade().is_none(), "old generation still alive");
    }

    #[test]
    fn concurrent_readers_never_fail_across_swap_and_rollback() {
        let (_dir, shared, pointer) = swap_fixture();
        let stop = Arc::new(AtomicBool::new(false));
        let failures = Arc::new(AtomicUsize::new(0));
        let reads = Arc::new(AtomicUsize::new(0));

        let mut readers = Vec::new();
        for _ in 0..4 {
            let shared = Arc::clone(&shared);
            let stop = Arc::clone(&stop);
            let failures = Arc::clone(&failures);
            let reads = Arc::clone(&reads);
            readers.push(std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let state = shared.active();
                    match crate::search::search(&state, "breast cancer", 10) {
                        Ok(_) => {
                            reads.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(_) => {
                            failures.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }));
        }

        std::thread::sleep(Duration::from_millis(50));
        fs::write(&pointer, "vB\n").expect("pointer");
        assert_eq!(shared.reload().expect("swap").index_version, "B");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(shared.index_version(), "B");
        fs::write(&pointer, "vA\n").expect("pointer");
        assert_eq!(shared.reload().expect("rollback").index_version, "A");
        std::thread::sleep(Duration::from_millis(50));

        stop.store(true, Ordering::Relaxed);
        for reader in readers {
            reader.join().expect("reader thread");
        }
        assert_eq!(failures.load(Ordering::Relaxed), 0, "failed searches");
        assert!(reads.load(Ordering::Relaxed) > 0, "no search ran");
        assert_eq!(shared.index_version(), "A");
    }

    #[test]
    fn failed_reload_keeps_the_old_index_serving() {
        let (_dir, shared, pointer) = swap_fixture();

        // The pointer names a directory that does not exist.
        fs::write(&pointer, "missing\n").expect("pointer");
        let error = shared.reload().expect_err("missing version");
        assert!(error.to_string().contains("not a directory"), "{error}");
        assert_eq!(shared.index_version(), "A");
        assert!(search(&shared.active()) > 0);
        assert_eq!(shared.generation(), 0);

        // The pointer names a directory that exists but is a broken index.
        let broken = pointer.parent().expect("pointer parent").join("vBroken");
        fs::create_dir_all(&broken).expect("broken dir");
        fs::write(
            broken.join(crate::state::INDEX_MANIFEST_FILE),
            "index_version=broken\n",
        )
        .expect("broken manifest");
        fs::write(&pointer, "vBroken\n").expect("pointer");
        let error = shared.reload().expect_err("broken version");
        assert!(
            error.to_string().contains("manifest") || error.to_string().contains("io"),
            "{error}"
        );
        assert_eq!(shared.index_version(), "A");
        assert!(search(&shared.active()) > 0);
        assert_eq!(shared.generation(), 0);
    }

    #[test]
    fn reload_without_a_pointer_is_an_error() {
        let (_dir, state) = test_state();
        let shared = ServerState::new(state, None, None);
        let error = shared.reload().expect_err("no pointer");
        assert!(error.to_string().contains("no index pointer"), "{error}");
    }

    #[test]
    fn swap_starts_with_an_empty_query_cache() {
        let (_dir, shared, pointer) = swap_fixture();
        let old = shared.active();
        old.cache_put(
            CacheKey::new(&old.index_version, "breast cancer", 10),
            Arc::new(Vec::new()),
        );
        assert_eq!(old.cache_len(), 1);

        fs::write(&pointer, "vB\n").expect("pointer");
        shared.reload().expect("swap");
        let new = shared.active();
        assert_eq!(new.index_version, "B");
        assert_eq!(new.cache_len(), 0, "cache survived the swap");

        // The cache key is version-scoped, so even a stale entry could never
        // be served for the new version.
        assert_ne!(
            CacheKey::new("A", "breast cancer", 10),
            CacheKey::new("B", "breast cancer", 10)
        );
    }
}
