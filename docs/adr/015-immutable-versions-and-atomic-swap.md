# ADR 015: Immutable versions and atomic swap

- Status: Accepted (CP13); zero-downtime swap demonstrated (drill: 1500 requests, 0 errors, p95 0.59 ms across swap + rollback, docs/logs/CP13.md)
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
- **The serving pointer is a `current` symlink** over the version directories
  (`/srv/browspriv/indexes/current -> vN`). The server is started against the pointer
  and resolves it at startup.
- **Swap = build alongside, repoint, restart.** Rollback = repoint to the previous
  version and restart (`docs/runbooks/rollback.md`); restarting is the safe flip because
  the server reads the pointer at startup.
- **The query cache cannot serve stale results across versions**: its key is the index
  version plus the normalized query and `k`, and the cache lives inside the process's
  `AppState`, so a version change (with the required restart) starts with an empty
  cache.
- **Artifacts are published to S3** (the artifacts bucket the instance may read), and
  the pointer is flipped on the instance after the artifact is in place; staging is
  smoke-tested before promotion (PRD 15.4).
- **Old versions are kept until the next release**, then deleted - on Linux, safe once
  unmapped.

## Evidence

- CP12 deployed staging with the artifacts bucket and a systemd unit pointing at the
  versioned index path; `/api/v1/stats` reported `index_version` from the manifest.
- CP21 rebuilt `data/indexes/v2` and the server logged `index version v2`, proving the
  served label follows the manifest of the directory it opened.
- The rollback runbook is written, with exact `ln -sfn` and restart commands.

## Alternatives

- **Overwrite the index in place**: rejected - corrupts concurrent readers and Windows
  cannot replace mapped files.
- **Hot swap inside the process (ArcSwap of an opened index)**: not implemented; it is
  what a zero-downtime swap would need, at the cost of making readers hold old
  segments until queries drain.
- **Blue/green second instance**: would give zero downtime but doubles the cost on a
  free-tier deployment; rejected for v1.

## Consequences

- The swap is now hot: the server holds the active index behind `RwLock<Arc<AppState>>`,
  each request takes one `Arc` snapshot, and `POST /admin/reload` (admin token) loads
  and swaps a new version atomically; a failed load leaves the old version serving
  (crates/server/src/swap.rs). The drill under continuous load recorded zero failed
  requests, so PRD F8's acceptance is met (docs/logs/CP13.md).
- Versioned directories cost disk; the ledger only keeps one active version plus one
  previous, and storage is the tight resource.
- The pointer is a deployment-level artifact (a pointer file on the instance) that the
  admin reload reads; rollback is repointing it and reloading.
- The drill is recorded in docs/logs/CP13.md and scripts/swap_drill.sh reruns it.
