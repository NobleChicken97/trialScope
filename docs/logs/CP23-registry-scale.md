# CP23 - Registry-scale measurement (staged)

Date: 2026-12-06. Court-ordered staged measurement: reclaim disk, run one
intermediate-size build with the demo live, and let measured peak disk and
server RSS decide the full-registry cutover.

Environment: WSL2 Ubuntu, repo `/root/projects/trialscope`, Rust 1.100.1,
`.venv` Python. The deployed demo was not touched; every server run below is
local (`build_index` + `browspriv-server` release binaries).

## 1. Reclaim

- Deleted `infra/envs/staging/.terraform` (777 MiB Terraform provider cache;
  `terraform init` re-downloads it).
- Kept `web/node_modules` (147 MiB): no node/npm/vitest process was running,
  but nothing confirms no web test is scheduled, so it was kept rather than
  guessed. Reclaim it after the web tests.
- `df -h /` (WSL ext4): **5.5G used before, 4.7G after** (951G available).
- The storage ledger counts the **WSL/Docker VHDX files' allocated size**, so
  it did not drop immediately (still 13.97 GB right after the delete). It is a
  sparse VHDX: after `fstrim -v /` and the final cleanup it shrank to 13.55 GB
  (ext4.vhdx 6.39 GB). If it does not shrink promptly, a Windows-side
  compaction (`wsl --shutdown` + `Optimize-VHD` or `diskpart compact vdisk`)
  forces it.

## 2-5. Measurements

Corpus: `scripts/fetch_registry_sample.py --limit 100000` fetched **100,000
studies** (complete, no early stop) from the ClinicalTrials.gov v2 API. The API
reported `totalCount = 614,857` for the registry on 2026-12-06, so the
full-registry scale factor is **6.149x**.

| Measurement | 9k sample (baseline) | 100k intermediate | Full registry (linear extrapolation) |
|---|---|---|---|
| Corpus (studies) | 9,000 | 100,000 | 614,857 (API totalCount) |
| Raw JSONL | 152 MB | 1,794,536,303 B (1.7 GB) | ~11 GB if kept raw - use the streaming fetch |
| Parsed store | 13 MB | 151,271,288 B (144 MiB) | ~0.9 GB |
| Index | 21 MB (21.2 MB) | 233,600,218 B (223 MiB), 17 segments, 2,076,838 terms, 32,299,581 postings | ~1.4 GB |
| Parse time | - | 75.91 s (1317 studies/s) | ~7.8 min |
| Index build time | - | 52.65 s | ~5.4 min |
| Index build peak RSS | - | 218,763,264 B (208.6 MiB; VmHWM 213,636 KiB) | ~1.3 GB |
| Server idle RSS | 187,478,016 B (183,084 kB) | 1,414,623,232 B (1,381,468 kB) | **~8.7 GB** |
| Server RSS after 5 queries | 188,276,736 B (183,864 kB) | 1,418,489,856 B (1,385,244 kB) | ~8.7 GB |

Server RSS is `/proc/<pid>/status VmRSS`, cross-checked against
`/metrics process_resident_memory_bytes` (1,414,651,904 B idle and
1,418,489,856 B after queries at 100k). Queries: three `GET /api/v1/search`
(diabetes, breast cancer chemotherapy, alzheimer) and two `POST /api/v1/match`
profiles; all returned 200.

### Disk free (df /, WSL ext4, available ~951G throughout)

| Step | Used | Available |
|---|---|---|
| Before reclaim | 5.5G | 951G |
| After `.terraform` delete | 4.7G | 951G |
| After release build | 4.9G | 951G |
| After 100k fetch | 6.6G | 950G |
| After parse | 6.7G | 949G |
| After index build | 7.0G (7,411,404,800 B) | 949G |
| After server runs | 7.0G (7,411,478,528 B) | 949G |

Index-build peak disk: **244 MiB** (max used 7,411,404,800 B - first sample
7,155,609,600 B, sampled every 2 s). The samples rise monotonically, so no
temporary merge spike was hidden; peak equals final index size plus ~22 MB of
overhead. The release compile happened before sampling started (target/ is
181 MB afterwards).

### Storage ledger (16 GB cap)

| Point | Total | WSL+Docker VHDX |
|---|---|---|
| Before | 13.97 GB | 13.33 GB |
| After reclaim, before compaction | 13.97 GB | 13.33 GB |
| After cleanup + fstrim | **13.55 GB** | 12.73 GB |

## Extrapolation

Explicit assumption: per-study cost is constant (linear scaling in document
count) - the same index configuration, segments and serving path at every size.
Scale factor 614,857 / 100,000 = 6.149.

- Server RSS: 1,414.65 MB x 6.149 = **8,699 MB (~8.7 GB)**.
- Cross-check with the two measured points: 183.1 MB at 9k -> 1,381.5 MB at
  100k is 7.55x RSS for 11.1x studies (power exponent ~0.84). The same power
  fit gives **~6.3 GB** at 614,857. Both models are an order of magnitude over
  1 GB; even a strongly sublinear model cannot reach it because 100k already
  exceeds the instance.
- Build peak RSS: 208.6 MiB x 6.149 = ~1.28 GiB.
- Store + index on disk: 384.9 MB x 6.149 = ~2.37 GB.

## Cutover gate

Gate (verdict): cut over only if RSS fits 1 GB **with margin** (30% -> 700 MB)
**and** peak disk fits; otherwise defer Tier 1.

- RSS at 100k alone is 1,381 MB = **1.97x the 1 GB instance** and 2.0x the
  700 MB gate. The 100k intermediate itself would not run on the 1 GB demo
  instance.
- Extrapolated RSS is 6.3-8.7 GB, i.e. 9-12x over the gate.
- Peak disk is fine: 244 MiB at 100k, ~1.5 GB extrapolated for the index build
  plus ~0.9 GB store, against 949 GB free on the WSL filesystem. Disk is not
  the blocker.

**Decision: DEFER Tier 1.** Keep the 9k sample demo live. The binding
constraint is server memory, not disk: the server already needs ~1.38 GB RSS
at 100k studies, and any scaling model puts the full registry far beyond the
1 GB instance. Unblock by reducing server memory (e.g. lazy/mmap store loading
instead of keeping documents resident) or by moving serving to a 4-8 GB
instance - then re-measure before rebuilding the full registry.

## Reproduce

```sh
.venv/bin/python scripts/fetch_registry_sample.py --limit 100000 --out data/raw/sample-100k.jsonl
PYTHONPATH=python .venv/bin/python -m ingest.cli --input data/raw/sample-100k.jsonl --out data/parsed/100k --snapshot 2026-12-06
cargo run --release -p browspriv-indexer --bin build_index -- --store data/parsed/100k --out data/indexes/100k
./target/release/browspriv-server --index data/indexes/100k --store data/parsed/100k --rules data/eligibility/v1 --addr 0.0.0.0:8081
```

## Cleanup

After the measurements were recorded: deleted `data/raw/sample-100k.jsonl`
(and its manifest), `data/parsed/100k` and `data/indexes/100k`; ran `fstrim -v /`.
`df` is back to 4.9G used (target/ grew 181 MB from the release build) and the
storage ledger is 13.55 GB of the 16 GB cap (was 13.97 GB before this run).
The 9k sample artifacts and the deployed demo are untouched.

## After the memory redesign (crates/server)

Date: 2026-12-06 (follow-up to CP23). Same corpus size and index shape:
re-fetched 100,000 studies, 17 segments, 2,076,838 terms, index
233,593,125 B (222.7 MiB), store 143.7 MiB. Same method: VmRSS from
`/proc/<pid>/status` of the release server, idle and after the same query
set (three GET searches, two POST matches).

### What held the memory (measured by construction)

The pre-redesign server was rebuilt with switches that skip one holder at
load time; each row is one server run against the same 100k index and
store.

| Variant (old code) | VmRSS idle (kB) | VmRSS after queries (kB) | Attributed |
|---|---|---|---|
| baseline | 1,381,564 | 1,383,648 | - |
| raw record lines disabled | 539,348 | 540,972 | 822 MB |
| TrialMeta vector disabled | 1,253,100 | 1,254,968 | 125 MB |
| eligibility rules disabled | 1,324,268 | 1,326,440 | 56 MB |
| query cache disabled | 1,381,628 | 1,383,616 | ~0 (empty at idle) |
| raw lines + TrialMeta disabled | 410,952 | 412,824 | 947 MB |

The raw JSON record of every trial was 60% of RSS; per-trial metadata
(nct id, title, status, phase, conditions, summary) another 9%. The
remaining ~378 MB is the segment reader (the 17 segment files are read
whole into `Vec<u8>`: 223 MiB of index), the NCT-id map, field lengths,
attributes and the process baseline. `TrialMeta.summary` was never read
by any endpoint.

### The redesign

- `crates/server/src/records.rs`: at load the store is decompressed once
  into a private temporary file while a per-record byte-offset table is
  kept (8 B per document). Trial detail, snippet construction and the
  country filter read one record with a positioned read. On Unix the
  sidecar is unlinked immediately, so a crash or SIGTERM cannot leak it;
  on Windows it is removed when the state is dropped.
- A `stream` backend (`BROWS_PRIV_RECORD_MODE=stream`) keeps no sidecar
  and re-decodes the compressed store per request: O(n) per request, for
  hosts without the sidecar disk. It is also the automatic fallback when
  the sidecar cannot be created.
- `TrialMeta` drops `summary`; search still keeps nct id, title, status,
  phase and conditions for result payloads. Snippets decode the record for
  the top-k results only.
- `doc_lengths` and `avgdl` were removed from `AppState` (only the average
  was used, and only at load time).

### Detail latency tradeoff (100k, trial endpoint)

| Backend | detail p50 | detail p95 | max | VmRSS idle |
|---|---|---|---|---|
| before (records in memory, 200 requests) | 0.5 ms | 0.7 ms | 1.6 ms | 1,381,564 kB |
| indexed sidecar (200 requests) | 0.5 ms | 0.7 ms | 1.6 ms | 468,560 kB |
| stream, no sidecar (20 requests) | 54.7 ms | 125.9 ms | 125.9 ms | 467,640 kB |

The stream backend is O(n): it decodes the store up to the wanted record,
so at the full registry (6.149x) it would cost ~0.3-0.8 s per detail
request, while the indexed sidecar stays sub-millisecond. The sidecar
costs 716,130,338 B of disk at 100k (the decompressed store; ~4.4 GB
extrapolated), transient and unlinked. Startup is unchanged - after
6.1-8.2 s vs before 6.2-7.1 s - because the loader already reads every
record; writing the sidecar is cheap next to tokenizing.

### Re-measurement at 100k

| Measurement | Before | After |
|---|---|---|
| Server idle RSS | 1,381,468 kB (1,414,623,232 B) | **468,560 kB (479,805,440 B)** |
| Server RSS after 5 queries | 1,385,244 kB (1,418,489,856 B) | 470,804 kB (482,103,296 B) |
| Server idle RSS at 9k | 183,084 kB | 101,616 kB |

Reduction at 100k: **913,004 kB (-66%, -892 MB)**, comfortably under the
700 MB cutover gate (459 MB).

### Search latency (loadgen, mixes from scripts/loadtest.sh)

- Cached mix (20 titles, 50 rps): p95 0.71 ms before, 0.62 ms after.
- Uncached mix (400 titles, defeats the 256-entry cache, 10 rps, median
  of 3 interleaved runs): p50 155.8 ms / p95 501.9 ms before, p50
  160.3 ms / p95 514.8 ms after - within 3%, no regression.
- Uncached mix at 50 rps is saturated both before and after (offered 50,
  achieved ~20 qps): p95 5.1 s before, 5.5 s after; queueing dominates in
  both, so it is not a useful regression signal.

### New extrapolation to the full registry

Scale factor 614,857 / 100,000 = 6.149, per-study cost assumed constant.

- Linear: 468,560 kB x 6.149 = 2,881,000 kB = **~2.8 GB** (was 8.7 GB).
- Power fit through the two after points (99.2 MB at 9k, 457.6 MB at
  100k: exponent 0.635) gives **~1.45 GB** (was 6.3 GB).
- Floor: the 223 MiB of segment files extrapolate to 1.37 GiB and the
  segment reader keeps them resident (crates/indexer, out of scope here).
  With eligibility rules at the same ~9% coverage (~344 MB) the full
  registry still needs ~2 GB even with zero record memory.

**Verdict:** the record store is no longer the blocker, and the 100k
intermediate now fits the 1 GB instance with margin. The full registry
still does not: the remaining floor is the resident segment files -
fixed by mmap'd segment reads (follow-up in crates/indexer) or a 4 GB
instance - plus compressed eligibility rules (follow-up in
crates/server/rules.rs).

### Tests

`cargo test -p browspriv-server` (88 lib tests): detail records still
round-trip through the loader, corrupt and truncated stores still fail
cleanly, both record backends are covered, and a 50k-document synthetic
store peaks at 21,415,580 B of heap (428 B per document, documented bound
500 B) - a regression that keeps records resident would exceed it.

### Reproduce (after)

```sh
cargo run --release -p browspriv-server --bin browspriv-server -- \
  --index data/indexes/100k --store data/parsed/100k --rules data/eligibility/v1 --addr 0.0.0.0:8081
# low-disk backend without the sidecar:
BROWS_PRIV_RECORD_MODE=stream cargo run --release -p browspriv-server --bin browspriv-server -- \
  --index data/indexes/100k --store data/parsed/100k --rules data/eligibility/v1 --addr 0.0.0.0:8081
```

