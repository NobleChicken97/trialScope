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
