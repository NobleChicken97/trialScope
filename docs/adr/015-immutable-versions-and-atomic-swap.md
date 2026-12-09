# ADR 015: Immutable versions and atomic swap

- Status: Accepted (CP13); hot swap implemented and demonstrated under load
  (drill: 1500 requests, 0 errors, p95 0.59 ms across swap + rollback, docs/logs/CP13.md)
- Related: PRD v1.1 sections 4.6, 7.4 (F8) and 15.4, `docs/runbooks/rollback.md`,
  `docs/runbooks/rebuild-index.md`, `docs/runbooks/refresh-snapshot.md`,
  `docs/logs/CP12.md`, `crates/server/src/state.rs`, ADR 007

## Context

PRD 7.4 and F8 require immutable index versions with an atomic swap and instant
rollback; the acceptance criterion for F8 is a swap under continuous load with zero
failed requests. PRD 4.6 adds a platform constraint: on Windows a memory-mapped file
cannot be deleted or overwritten while mapped, unlike on Linux, so in-place index
overwrites are unsafe; the design is a new directory per version plus a pointer, with
old versions deleted only after they are unmapped. The deployment is one small
instance (ADR 016) with S3-published artifacts.

## Decision

- **Every index build is a new versioned directory** (`data/indexes/vN`) with its own
  manifest and checksums. A published version is never overwritten; a rebuild is a new
  directory (`docs/runbooks/rebuild-index.md`: "never overwrite a published version").
- **The serving pointer is a one-line file** (`data/indexes/CURRENT`) or an
  equivalent `current` symlink over the version directories
  (`/srv/browspriv/indexes/current -> vN`); `--pointer`
  (`BROWS_PRIV_INDEX_POINTER`) names the file. The server resolves it at startup and
  re-reads it on every reload.
- **Swap = build alongside, publish, repoint, reload.** `POST /admin/reload` with the
  admin token loads the pointed-to version and swaps it in without a restart; in-flight
  requests finish on the old generation's `Arc`, and a failed load leaves the old
  version serving (`docs/logs/CP13.md`). Rollback = repoint to the previous version and
  reload (`docs/runbooks/rollback.md`); a deployment without `--pointer` uses
  repoint-and-restart (the CP12 unit passes an explicit `--index` path, so that path or
  the unit changes with the version).
- **The query cache cannot serve stale results across versions**: its key is the index
  version plus the normalized query and `k`, and each generation has its own cache
  inside its `AppState`, so a swap starts with an empty cache.
- **Artifacts are published to S3** (the artifacts bucket the instance may read), and
  the pointer is flipped on the instance after the artifact is in place, then the
  server is reloaded; staging is smoke-tested before promotion (PRD 15.4).
- **Old versions are kept until the next release**, then deleted - on Linux, safe once
  unmapped.

## Evidence

- CP12 deployed staging with the artifacts bucket and a systemd unit pointing at the
  versioned index path; `/api/v1/stats` reported `index_version` from the manifest.
- CP21 rebuilt `data/indexes/v2` and the server logged `index version v2`, proving the
  served label follows the manifest of the directory it opened.
- The rollback runbook documents the `current`-symlink layout with exact `ln -sfn`
  and restart commands for the explicit-index unit; the hot-swap drill drives the same
  pointer with `POST /admin/reload`.

## Alternatives

- **Overwrite the index in place**: rejected - corrupts concurrent readers and Windows
  cannot replace mapped files.
- **Repoint and restart only** (the v1 mechanism): superseded as the primary path by
  the in-process hot swap, which has no restart gap and lets in-flight requests drain
  on the old generation; it remains the fallback for a unit started with an explicit
  `--index` path.
- **ArcSwap instead of `RwLock<Arc<AppState>>`**: not needed; the read lock is held
  only for the `Arc` clone, so a swap never waits on in-flight requests.
- **Blue/green second instance**: would give zero downtime but doubles the cost on a
  free-tier deployment; rejected for v1.

## Consequences

- Swaps are hot: the server holds the active index behind `RwLock<Arc<AppState>>`,
  each request takes one `Arc` snapshot, and `POST /admin/reload` (admin token) loads
  and swaps a new version atomically; a failed load leaves the old version serving
  (`crates/server/src/swap.rs`). The drill under continuous load recorded zero failed
  requests, so PRD F8's acceptance is met (`docs/logs/CP13.md`).
- Versioned directories cost disk; the ledger only keeps one active version plus one
  previous, and storage is the tight resource.
- The pointer is a deployment-level artifact (a pointer file on the instance) that the
  admin reload reads; rollback is repointing it and reloading. The served
  `index_version` follows the manifest of the directory that was loaded.
- The drill is recorded in docs/logs/CP13.md and scripts/swap_drill.sh reruns it.
