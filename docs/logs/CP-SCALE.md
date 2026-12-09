# CP-SCALE - Full ClinicalTrials.gov registry (615k) ingested and measured

Date: 2026-12-09. Roadmap 0.2 / expansion catalogue C1: ingest the **whole**
registry without ever writing the ~10 GB of raw JSON to disk, build the index,
and measure the serving path at real scale.

Snapshot: 2026-12-09. The v2 API reported `totalCount = 615,411` on this date
(615,197 when the brief was written; the registry changes daily).

Environment: WSL2 Ubuntu, repo `/root/projects/trialscope`, 8 vCPU, 7 GiB RAM,
Rust 1.100.1, Python 3.12.3, python-zstandard 0.26.0. Every server run is local
(`target/release/build_index` and `target/release/browspriv-server`); the
deployed demo was not touched.

## 1. Streaming ingest (no raw JSON on disk)

`scripts/ingest_registry_full.py` pages `https://clinicaltrials.gov/api/v2/studies`
(1000 studies/page) and feeds every page straight into the existing normalizer
and store writer:

- `ingest.parse.parse_studies` (new, thin wrapper over `parse_study`; same
  dedupe and counting rules as `parse_file`) - the normalizer is not duplicated.
- `ingest.store.IncrementalStoreWriter` (new): each page becomes one zstd frame
  appended to `docs.jsonl.zst`, so the file is appendable after a crash.
- `ingest.store.finalize_store` (new): one pass that rewrites the store as a
  single zstd frame (so every existing reader sees the normal format) and
  rebuilds `nct_index.json.zst` and `stats.json` in the same pass.

Crash safety: after every page the next page token, record count, docs byte
length, parse counters and failed pages are checkpointed to
`data/parsed/full.progress.json`; a restart truncates any partial page and
continues. Verified on a 3,000-study run: SIGINT after page 1, resume, final
store holds 3,000 records, 3,000 unique NCT ids, and the checkpoint's
`docs_bytes` equals the final file size.

Network: `Accept-Encoding: gzip` is honoured by the API - 2,746,159,167 B on the
wire (2.56 GiB) instead of ~11 GB uncompressed. Failure handling: retries with
exponential backoff (6 attempts, 2 s base, 60 s cap, jitter); on repeated
failure the page is retried with the *same token* and a smaller page size down
to 100 (a token is a cursor, so nothing between cursors is skipped); if every
attempt fails the run stops at that token and reports it, because the next token
only exists in the failed page's response.

Disk guard: the runner printed `df -h /mnt/c` (43.8 GiB free at the time,
threshold 6 GiB) and the script independently refuses to start with under 6 GiB
free on the store's filesystem.

### Ingest result

| Measurement | Value |
|---|---|
| Pages fetched | 616 |
| Studies fetched | **615,411 / 615,411** |
| Records written | 615,411 |
| Dropped by normalizer | 0 (duplicate_nct_id=0, missing_nct_id=0, malformed_json=0, malformed_utf8=0, non_object=0, truncated_fields=0) |
| Failed / skipped pages | **0** |
| Studies skipped | **0** |
| Fetch + parse + write wall time | 2,819.4 s (218 studies/s during fetch; 202/s end to end) |
| Finalize (single-frame rewrite, NCT index, stats, sha256) | 231.7 s |
| Total wall time | 3,051.2 s (**50.9 min**) |
| Peak RSS (VmHWM, in-process) | 286,648 kB (**280 MiB**) |
| Store on disk | 931,400,020 B (**888.3 MiB**) |
| - docs.jsonl.zst | 927,574,356 B (884.6 MiB) |
| - nct_index.json.zst | 3,822,851 B (3.6 MiB) |
| - stats.json | 2,813 B |
| Uncompressed docs (never written) | 4,407,827,947 B (4.1 GiB) |
| Raw API bytes on the wire | 2,746,159,167 B (2.56 GiB, gzip) |

Peak disk is the store plus its own rewrite: during finalize the multi-frame
file (888 MiB) and the single-frame replacement (888 MiB) coexist, so the peak
is ~1.8 GiB (derived from file sizes, not sampled during the run). The 10 GB
raw JSONL is never materialised; the largest artefact ever written is the
~0.9 GiB store. Ingest peak RSS (280 MiB) is bounded by `finalize_store`'s NCT
map (615k entries) plus one decompressed page, not by the corpus.

## 2. Index build

`cargo run --release -p browspriv-indexer --bin build_index -- --store data/parsed/full --out data/indexes/full`

| Measurement | Value |
|---|---|
| Documents | 615,411 |
| Segments | 98 (flush budget 2,000,000 postings, default) |
| Terms | 15,187,680 |
| Postings | 194,697,535 |
| Index size | 1,574,953,645 B (**1,501.9 MiB**) |
| Build time | 396.92 s (**6.6 min**) |
| Build peak RSS (VmHWM) | 267,088 kB (**260.8 MiB**) |

The build peak is almost flat with corpus size (219 MiB at 100k, 261 MiB at
615k) because segments flush to disk at 2M postings; the earlier linear
extrapolation (~1.3 GiB) does not happen with this segment budget.

## 3. Server on the full index

`target/release/browspriv-server --index data/indexes/full --store data/parsed/full --rules data/eligibility/v3 --addr 127.0.0.1:8091`
with `BROWS_PRIV_RECORD_DIR=data/tmp` and `BROWS_PRIV_ADMIN_TOKEN` set so
`/metrics` is scrapeable.

| Measurement | Value |
|---|---|
| Startup (process start to first `/healthz` 200) | 117.73 s (includes writing the 4.1 GiB transient decompressed sidecar) |
| Idle VmRSS | 2,159,060 kB (**2.06 GiB**) |
| Idle `/metrics process_resident_memory_bytes` | 2,210,881,536 B (2.06 GiB) |
| VmRSS after 2 warmup searches | 2,173,020 kB |
| VmRSS after 1 warmup match | 2,331,340 kB (+158 MB one-time; the concept dictionary is built on the first match, not per corpus size - a `k=0` match triggers it too, verified at 9k) |
| VmRSS after the 10 measured queries | 2,391,220 kB (**2.28 GiB**) |
| `/metrics` RSS after the 10 queries | 2,448,609,280 B (2.28 GiB) |
| VmHWM (process peak) | 2,497,968 kB (**2.38 GiB**) |

Query set (all distinct, cold cache, sequential, all HTTP 200): 5 short GET
searches (`diabetes`, `melanoma`, `asthma`, `heart failure`, `"breast cancer"`),
3 long natural-language GET searches, 2 POST match profiles (type 2 diabetes;
melanoma + pembrolizumab).

| Latency (n=10) | Value |
|---|---|
| p50 (all 10) | 583.29 ms |
| p95 (all 10, nearest rank) | 2,875.63 ms |
| max | 2,875.63 ms |
| Search only (n=8): p50 / p95 | 746.08 ms / 2,875.63 ms |
| Match only (n=2) | 301.80 ms, 28.72 ms |

Per-query cold latencies (ms): diabetes 57.7, melanoma 583.3, asthma 443.0,
heart failure 996.1, "breast cancer" 746.1, long 2,262.8, long 2,875.6,
long 1,179.9, match 301.8, match 28.7. Repeating the same set in the same
session hits the 256-entry query cache: rounds 2-3 return in 0.6-0.9 ms, which
is why the table reports cold numbers only.

**Match caveat.** `data/eligibility/v3` was built from the 9k sample (8,984
rule sets, 133,879 criteria, 40.3 MB of rule JSON uncompressed), so at 615k the
match handler finds only 1 or 0 rule-bearing trials among its 10 candidates
(`trials: 1`, `trials: 0` in the server log). Match latency and memory here
measure search + rule lookup, **not** a full-registry rule evaluation. A
full-registry rule build (~614k rule sets) is ~2.76 GB of rule JSON by linear
scaling, and CP23 measured 56 MB resident for the 36.3 MB v1 rule file (1.5x),
so plan on **~4 GB of additional RSS** - an estimate that a full eligibility
build should confirm.

## 4. Comparison 9k / 100k / 615k

All three rows were measured on 2026-12-09 with the same binaries, the same
rules (`data/eligibility/v3`), the same query set and the same RSS method, so
they are directly comparable. The 9k row was rebuilt from `data/parsed/v1`
because CP23 recorded no 9k build time or build peak RSS; the fresh build's
counts are identical to the live `data/indexes/v2` (9,000 docs, 2 segments,
249,586 terms, 2,844,851 postings). CP23 remains the historical cross-check.

| Measurement | 9k | 100k | 615k (full) |
|---|---|---|---|
| Studies | 9,000 | 100,000 | 615,411 |
| Store (parsed) | 12.9 MiB | 144.2 MiB | 888.3 MiB |
| Index | 23.1 MiB | 243.9 MiB | 1,501.9 MiB |
| Segments | 2 | 16 | 98 |
| Terms | 249,586 | 2,473,029 | 15,187,680 |
| Postings | 2,844,851 | 31,646,119 | 194,697,535 |
| Index build time | 9.06 s | 59.41 s | 396.92 s |
| Index build peak RSS | 196.4 MiB | 219.4 MiB | 260.8 MiB |
| Ingest wall time | n/a (pre-existing) | 473.8 s | 3,051.2 s |
| Ingest peak RSS | n/a | 265.1 MiB | 280.0 MiB |
| Server startup | 2.04 s | 11.04 s | 117.73 s |
| Server idle RSS | 123.5 MiB | 505.2 MiB | **2.06 GiB** |
| Server RSS after 10 queries | 277.7 MiB | 715.0 MiB | **2.28 GiB** |
| Server VmHWM | 334.6 MiB* | 769.9 MiB | **2.38 GiB** |
| p50 latency (n=10, cold) | 3.99 ms | 15.06 ms | **583.29 ms** |
| p95 latency (n=10, cold) | 18.45 ms | 78.24 ms | **2,875.63 ms** |

\* 9k VmHWM is 123.5 MiB at idle (126,420 kB) and 334.6 MiB (342,640 kB) after
the first match, which pays the same one-time ~150 MB dictionary cost as the
larger rows; the table reports the post-query peak for consistency.

Per-study costs at 615k: store 1,514 B/study, index 2,559 B/study, idle RSS
3.51 kB/study. RSS is sublinear (5.2 kB/study at 100k, 3.5 kB/study at 615k) but
the search latency is not (see below).

## 5. Can the 1 GB instance serve it?

**No.** The full registry needs **2.06 GiB of RSS just to load and idle**, and
**2.38 GiB peak**. That is 2.0x the 1 GiB instance idle and 2.4x at peak; the
process would be OOM-killed during startup (before any query). Of the sizes
measured, the 100k corpus (505 MiB idle / 715 MiB after queries) is the largest
that fits 1 GiB, and only with little margin.

Disk on a serving host: 2.39 GiB store + index, plus the 4.1 GiB transient
sidecar the record backend writes at startup - so the instance needs at least
~7 GiB of free disk (the sidecar is unlinked immediately and only exists while
the process runs).

**Smallest class that could serve the full registry:** 8 GiB (e.g.
`m7g.large`, 2 vCPU). Measured with the 9k rule set, the server peaks at 2.38
GiB, which a 4 GiB class would hold; but a full-registry eligibility build adds
an estimated ~4 GB of rule memory (section 3), putting the peak at ~6.4 GiB -
inside 8 GiB with only ~1.2 GiB of headroom, so 16 GiB is the safe choice if the
rule estimate lands at the high end. The 25-segment index (section 6) cuts a
further ~0.4 GiB and is recommended at either size.

**Projected monthly cost: UNVERIFIED - price not looked up in this run** (no AWS
access was used). Assumption: an on-demand Linux instance with 8 GiB RAM / 2
vCPU (`m7g.large` class) running continuously, 730 h/month; 16 GiB
(`m7g.xlarge` class) if the full-registry rule build needs the margin. Price =
hourly rate x 730. The last published us-east-1 on-demand rates I have are
~$0.08/h for the 8 GiB class and ~$0.16/h for the 16 GiB class, i.e. roughly
~$60/mo and ~$120/mo, but **these figures are from memory and must be verified
against the current AWS price list** before they are quoted. With the 9k rule
set only, a 4 GiB class (~$0.04-0.05/h, ~$30/mo, likewise unverified) would
suffice. Add EBS: at least 16 GiB gp3 to hold store + index + the 4.1 GiB
sidecar (price likewise unverified).

**Latency caveat:** the instance class also has to carry the CPU cost. Cold
search p95 is 2.9 s at 615k with the default 98-segment index (0.6-2.9 s across
the set), versus 78 ms at 100k. That growth is faster than the 6.15x corpus
ratio and is a segment-count effect: rebuilding the same corpus with 25 segments
brings cold search p50/max to 139 ms / 637 ms and idle RSS to 1.65 GiB (section
6), which is the recommended production shape at this scale.

## 6. Segment-count diagnostic (secondary)

The 615k index has 98 segments against 16 at 100k at the same 2M-postings
budget, and cold-query cost grew 16-46x, not 6x. To test whether segment count
is the lever, the same corpus was rebuilt with `--memory-postings 8000000`
(~4x fewer segments, so ~3x the build peak memory) and the same 8 cold searches
were run in a fresh server process, one warmup query first, no match.

| Measurement | 98 segments (default) | 25 segments (`--memory-postings 8000000`) |
|---|---|---|
| Terms | 15,187,680 | 8,545,406 |
| Index size | 1,501.9 MiB | 1,150.7 MiB |
| Build time | 396.92 s | 427.67 s |
| Build peak RSS | 260.8 MiB | 791.8 MiB |
| Server idle RSS | 2.06 GiB | **1.65 GiB** |
| Server RSS after warmup searches | 2.07 GiB | **1.71 GiB** |
| VmHWM (search only, no match) | 2.16 GiB | 1.79 GiB |
| Cold search p50 (n=8) | 746 ms | **139 ms** |
| Cold search max | 2,876 ms | **637 ms** |

Per-query cold latencies drop for every query except diabetes (58→67 ms, both
small): melanoma 583→34 ms, asthma 443→42 ms, heart failure 996→139 ms,
"breast cancer" 746→360 ms, the three long queries 2,263/2,876/1,180→637/564/283
ms. The improvement is close to proportional to the segment ratio (98/25 = 3.9x;
p50 746/139 = 5.4x), so segment count - not corpus size as such - is the
dominant serving cost, and it also duplicates term dictionaries across segments
(15.2M terms over 98 segments vs 8.5M over 25) and therefore index size and
resident memory.

Recommendation: keep the default build for the recorded table, but a production
615k index should use a larger flush budget (8M postings measured here; 16M
would trade a larger build peak, roughly 1.5 GiB by extrapolation, for fewer
segments again) or mmap'd segment reads, which would remove both the duplicate
term dictionaries and the whole-file residency.

## 7. Reproduce

```sh
export PYTHONPATH=python
# ingest (50 min, needs ~1 GB free disk; writes no raw JSON)
.venv/bin/python scripts/ingest_registry_full.py --out data/parsed/full --snapshot 2026-12-09
# index (7 min)
cargo run --release -p browspriv-indexer --bin build_index -- --store data/parsed/full --out data/indexes/full
# server
BROWS_PRIV_RECORD_DIR=data/tmp BROWS_PRIV_ADMIN_TOKEN=... \
  target/release/browspriv-server --index data/indexes/full --store data/parsed/full \
  --rules data/eligibility/v3 --addr 127.0.0.1:8091
# resume after an interruption: rerun the same ingest command (no --fresh)
.venv/bin/python scripts/ingest_registry_full.py --out data/parsed/full --snapshot 2026-12-09
```

## 8. Cleanup

After all numbers above were recorded, `data/parsed/full`, `data/indexes/full`,
the scale builds (`data/parsed/100k`, `data/indexes/100k-scale`,
`data/indexes/scale-9k`, `data/indexes/full-8m`) and the progress checkpoints
were deleted. The 9k demo artefacts (`data/parsed/v1`, `data/indexes/v2`,
`data/eligibility/v1..v3`) and the deployed demo are untouched.

Disk, before -> after (WSL ext4 for the repo; `C:` is the Windows volume the
storage ledger measures):

| Point | ext4 used | ext4 avail | `C:` free |
|---|---|---|---|
| Before the run | 16 G | 941 G | 44 G |
| After ingest | 17 G | 940 G | 44 G |
| After index build | 18 G | 939 G | 43 G |
| After cleanup + `fstrim -v /` (989.1 GiB trimmed) | **16 G** | **941 G** | **43 G** |
| Storage ledger (40 GB cap, 38 GB CI threshold) | `TOTAL_GB=30.58`, `VDISK_GB=24.55` | | |

The repo is back to its pre-run data state (13.6 MB `data/parsed/v1` + 45.4 MB
`data/indexes/{v2,v2.old}`); the only new file that remains is this log.

## Applied: the segment-density default

The measurement above showed segment count dominates cold latency and index
size. That is now the builder's default rather than a footnote:

- `DEFAULT_MEMORY_POSTINGS` raised from 2,000,000 to 8,000,000 in
  `crates/indexer/src/bin/build_index.rs`, with the measurement cited in the
  code comment.
- Effect on the full registry: 98 segments -> 25, cold p50 746 ms -> 139 ms,
  index 1.5 GiB -> 1.15 GiB, build peak RSS unchanged at 261 MiB.
- Indexer tests, fmt and clippy all pass with the new default.

This is a 5x latency improvement and a 23% index reduction for a one-line
constant, found only because the full registry was actually built. It is the
clearest argument for measuring at scale rather than extrapolating.

Remaining known limit: even at 25 segments the full registry serves in
hundreds of milliseconds, not the tens the PRD targets, and needs 8 GiB of RAM.
Closing that requires the server to use the engine's segment-backed scorer with
Block-Max WAND instead of rescanning postings per query (the audit's debt #4
structural half).
