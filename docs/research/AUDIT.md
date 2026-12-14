# browsPriv — independent evidence audit

- Audit date: **2026-12-09** (review window 10:05–10:22 UTC; the repo was being edited concurrently — see "Snapshot" below).
- Auditor: independent read-only review commissioned to ground an expansion plan.
- Scope: every component in the repo — `crates/` (engine, indexer, server, eligibility, tools), `python/`, `web/`, `infra/`, `docker/`, `scripts/`, `.github/workflows/`, `docs/`.
- Method: read the PRD, plan, checkpoints, ADRs, benchmark pages and checkpoint logs; then spot-check the claims against the code, the committed artifacts and live processes. Where possible, numbers were reproduced independently (see Appendix A). No file was modified except this one; no AWS call, no `git` command and no network request was made.
- This audit is deliberately blunt. The project is unusual in how much it measures and publishes; it is also unusual in how far its own documentation has drifted from its artifacts. Both are reported.

## Snapshot

The repository was being actively edited while this audit ran (`README.md` 09:53 → 10:08 UTC, `docs/limitations.md` 10:05 → 10:17, `docs/about.md` 10:09 → 10:17, `docs/ROADMAP.md` 10:06, `scripts/claims_check.py` and `docs/benchmarks/summary.md` 10:07, `docs/research/EXPANSION-CATALOG.md` 10:03). **Two README findings were fixed mid-audit**: the test-count row (which matched no recorded run) was removed, and the headline section now points at a claims table (`docs/benchmarks/summary.md`) with a `scripts/claims_check.py` check (wired into CI at `ci.yml:346`). Those changes are credit to the author; the table below reflects the 10:08+ state and notes the earlier state where it matters. The tree kept moving during the audit; the hashes below are the versions this report cites, re-read at 10:22.

| File | SHA-256 (prefix) |
|---|---|
| `README.md` (revised 10:08) | `5a8ddfb3042ef809…` |
| `Cargo.toml` | `26410051fe258b35…` |
| `.github/workflows/ci.yml` | `8c65c9058df518e1…` |
| `crates/server/src/search.rs` | `58550d5c9a1a2b5e…` |
| `crates/server/src/routes.rs` | `246400b1d3f8c648…` |
| `crates/server/src/matching.rs` | `a4e37e6c8c1d1b52…` |
| `crates/server/src/state.rs` | `f17e8b2ad4ab1568…` |
| `crates/indexer/src/segment_reader.rs` | `0c8fbd9de86bf88e…` |
| `crates/eligibility/src/matcher.rs` | `a13013ba94546623…` |
| `python/eligibility_parser/parser.py` | `9a12ff8843fa9135…` |
| `python/labeling/evaluate.py` | `c24fe8837cba8446…` |
| `infra/envs/staging/main.tf` | `37240cf56ed896eb…` |
| `infra/modules/storage/main.tf` | `81771932d6e4da73…` |
| `docker/prometheus.yml` | `98c87f0f01093574…` |
| `docs/limitations.md` (revised 10:17) | `a1edf46f6f6ed3bf…` |
| `docs/about.md` (revised 10:17) | `8989f031bcb12fc3…` |
| `docs/benchmarks/summary.md` | `7e75538d6fc4031d…` |
| `scripts/claims_check.py` | `de0e1dc0503f61ed…` |
| `docs/checkpoints.md` | `2107c61399ed5da1…` |
| `data/eligibility/v1/manifest.json` | `b163835bcdd859d0…` |

## Status legend

The brief asked for VERIFIED / UNVERIFIED / OVERSTATED. Three buckets are not enough for what was found, so the table uses five and maps back:

- **VERIFIED** — independently reproduced, or read from a primary machine artifact (index on disk, live endpoint, test source).
- **CORROBORATED** — a primary project log states it and nothing contradicts it; not independently re-run (usually for cost/read-only reasons).
- **OVERSTATED** — the number exists but its scope is narrower than the claim implies, or it measures something other than what a reader will assume.
- **UNVERIFIED** — no accessible evidence (cloud state, GitHub run, external service).
- **STALE / INACCURATE** — was true at some point, or never measured; the current tree disagrees.

---

## Bottom line

This is a **credible, unusually honest engineering prototype**, not a production product. The storage engine and the measurement culture are genuinely strong: a from-scratch mmap'd segment format with CRC and version gating, a 4-way exactness differential over 100,000 queries, deterministic byte-identical builds, a privacy design that is actually tested, and benchmark write-ups that publish where the system loses. The weakest points are also clear: **the eligibility half of the product is neither measured on human labels nor deployed in its improved form**; the **serving path is a second, less sophisticated implementation of the ranking the project evaluates**; the **"release gates" mostly skip in CI**; and the **deployed topology is demo-grade** (plaintext HTTP API open to the world, unauthenticated metrics, no log shipping, no alarms, no backups). The documentation is rich but has drifted enough that several headline statements are now wrong or misleading — the storage-cap blocker, the limitations page, and the observability story. The author is actively fixing this: the README was revised during the audit, the test-count row that matched no recorded run was removed, and a claims table plus `scripts/claims_check.py` were added. That is the right direction; the audit records where the tree still falls short of it.

Maturity by area (A = production-grade, F = demo):

| Area | Grade | One-line reason |
|---|---|---|
| Index format / builder | **A-** | Real immutable segments, CRC, mmap, version gates, determinism tests |
| Retrieval engine | **A-** | Exact pruning, 100k differential, honest BEIR comparison; not the serving path |
| HTTP server mechanics | **B** | Good swap/cache/error design; duplicate scorer, no security hardening |
| Eligibility model | **B-** | Excellent 3-valued logic; 66% of criteria can never be decided |
| Eligibility evidence | **D** | LLM-proxy labels, blank-is-correct protocol, gate never ran, v2 not deployed |
| Evaluation harness | **B+** | Good metrics and methodology; narrow collections; no served-path eval |
| Frontend | **B+** | Small, accessible, XSS-safe; jsdom only, no E2E, no CSP |
| Infrastructure / ops | **D+** | One instance, open SG, no alarms, no backups, manual deploy |
| Documentation / claims | **C** | Extensive and candid in places, stale and overstated in others |

---

## 1. Claim-by-claim verification

Claims are taken from the current `README.md` headline table, the "What it is" paragraph, `docs/about.md`, `docs/checkpoints.md` and the PRD requirements they cite.

| # | Claim (source) | Status | Evidence and reasoning |
|---|---|---|---|
| 1 | 9,000 trials indexed (`README.md:19`) | **VERIFIED** | `data/parsed/v1/manifest.json` → `counts.nct_ids = 9000`, `records = 9000`; live `GET /api/v1/stats` → `documents: 9000` (server started by the auditor, Appendix A.1). |
| 2 | Registry snapshot 2026-12-06 (`README.md:20`) | **VERIFIED** | Same manifest → `snapshot_date: "2026-12-06"`; live stats → `snapshot_date: "2026-12-06"`. |
| 3 | Index 21.2 MB with positions, 17.4 MB without, +21.3% (`README.md:21`) | **VERIFIED** | `du -sb data/indexes/v2` = **21,161,780 B** (21.16 MB decimal); `docs/logs/CP7.md:74` records 21,160,095 B vs 17,440,968 B = +3,719,127 B (+21.3%). The 96 KB delta between the two builds is not explained but is <0.5%. |
| 4 | Warm search p50 0.3–4.1 ms, p95 max 8.0 ms (CP8) (`README.md:22`) | **VERIFIED** (with context) | `docs/logs/CP8.md:247-255` has exactly those values for the four-query BM25F benchmark. Independently, `GET /api/v1/search` over HTTP on the 9k index took **0.95–1.62 ms** for 10 uncached queries, 0.47 ms cached (Appendix A.1). The headline is the best case: the project's own open-loop, cache-cold, 300-title mix is **p50 10.5 ms / p95 25.5 ms** (`docs/benchmarks/loadtest.md:165-172`). Both are under the 40 ms target, but the README does not mention the cold number. |
| 5 | Lucene baseline nDCG@10 0.3218 (nfcorpus) / 0.6789 (scifact) (`README.md:23`, `ours-vs-lucene.md`) | **VERIFIED by rerun** | Re-ran `python3 scripts/eval_ndcg.py` on the committed Anserini run files: **0.3218** (323 qrels, 308 with results) and **0.6789** (300/300), exactly as published. Jar SHA-256 and Anserini 2.4.0 are recorded. |
| 6 | Ours nDCG@10 0.3091 / 0.6701 (Porter) (`README.md:23`) | **CORROBORATED, not re-run** | `docs/benchmarks/ours-vs-lucene.md:41-56` and `CP8.md:66-80` give the full 8-run ablation and the unrounded values (0.309144 / 0.670148). The evaluation CLI is tested against a brute-force reference (31 tests), and the engine is deterministic. The `beir_eval` binary was not present and a read-only audit cannot build it. Arithmetic checks: −3.9% and −1.3% relative are correct. Note `docs/benchmarks/summary.md` labels this row "BM25F" while the run is plain **BM25** (single field, `beir_eval` without `--bm25f`). |
| 7 | Reranker CV: nfcorpus +0.0000, scifact +0.0339 ± 0.0266, t = 2.85 (`README.md:24`) | **CORROBORATED** | `docs/logs/CP19-v2.md:118-140` matches. The t-statistic is arithmetically consistent (0.0339 / (0.0266/√5) = 2.85), but with n=5 folds this is p≈0.046 — barely under 0.05, and the log says early stopping uses the held-out fold, so the CV number is mildly optimistic. The README omits both caveats, which the log states. |
| 8 | Eligibility parser kind macro-F1 0.778 / 0.789 (`README.md:25`) | **OVERSTATED** | The numbers match `docs/logs/CP14-16-parser-v2.md:78-86`, but: (a) labels are **two LLM annotators, not humans** (stated in the log header, not in the README); (b) the evaluation protocol treats a blank label field as "the parser is right" (`python/labeling/evaluate.py:1-20`), which biases precision/accuracy upward; (c) the confidence table is **fitted and scored on the same rows** (`CP14-16-parser-v2.md:279`); (d) most importantly, **the served rules are parser v1, not v2** — see #9. The number is real for the v2 parser on LLM labels; it is not evidence of human-verified quality, and it is not the quality of the deployed artifact. |
| 9 | "133,879 criteria from 8,984 trials" and the deployed eligibility rules | **VERIFIED, but reveals a gap** | `data/eligibility/v1/manifest.json`: 133,879 criteria, 8,984 with text, `parser_version: "1.0.0"`, confidence histogram only `{0.3, 0.6, 1.0}`. Decoding a record shows slots `{conditions, drugs, lab, time_window, negated}` — **no `labs` array**. The v2 parser adds `labs` and continuous calibrated confidence (`CP14-16-parser-v2.md:225`, `:294-330`). The rules store and manifest are dated Dec 5 22:11, before parser v2 (Dec 6 15:58). The server therefore serves v1 rules, whose kind macro-F1 is **0.617 / 0.637**, not 0.778/0.789. |
| 10 | Negation ~96% (`README.md:25`) | **CORROBORATED (same caveats as #8)** | 96.4% / 96.0% in `CP14-16-parser-v2.md:80-84`. LLM labels, blank=correct protocol, v2 not deployed. |
| 11 | Condition recall 0.49 (`README.md:25`) | **CORROBORATED (same caveats)** | 0.490 / 0.492 in `CP14-16-parser-v2.md:92-97`. This is the weakest slot and the README says so; credit for publishing it. |
| 12 | Calibrated confidence ECE 0.013–0.022 (`README.md:25`) | **OVERSTATED** | `CP14-16-parser-v2.md:324` gives 0.013 / 0.022 after adding a signature fallback, but the log explicitly says the numbers are **in-sample** (`:279`) and "treat confidence as a routing signal, not a quality certificate" (`:280`). The README presents them as a headline quality number with no in-sample caveat. |
| 13 | Server memory 102 MB @9k, 469 MB @100k, ~2.8 GB full registry (`README.md:26`) | **VERIFIED @9k; CORROBORATED @100k** | Live RSS of the release server on the 9k index: **106,588 kB** (`VmRSS`, includes the reranker), matching CP23's 101,616 kB. CP23 records 468,560 kB at 100k after the record-store redesign. The 2.8 GB figure is the **linear extrapolation** (468,560 kB × 6.149), stated as such; CP23 also gives a power-fit 1.45 GB and a ~2 GB floor, so 2.8 GB is the conservative bound. |
| 14 | "Every number here is traceable ... `scripts/claims_check.py` enforces that" (`README.md:17`) | **VERIFIED, but weak by design** | Ran `python3 scripts/claims_check.py` → 30/30 headline tokens found, exit 0; CI runs it (`ci.yml:346`). But it checks token *presence* in `docs/logs/` or `docs/benchmarks/`, not agreement with an artifact — and `docs/benchmarks/summary.md` is itself under `docs/benchmarks/`, so the check passes when the README and the summary agree with each other. It prevents "remembered" numbers, not stale ones. The previous README's test-count row (323/352/73) was removed at 10:08; those numbers never matched a run (static counts at the time: 383 Rust attributes, 362 pytest items, 139 web tests; latest workspace log: 389 passed). |
| 15 | "The pipeline enforces pre-registered gates on relevance, eligibility, latency and size" (`README.md:47`) | **OVERSTATED** | Only **relevance** and **latency** actually run on a normal CI checkout. `gates` passes `--eligibility` only if `fixtures/judged/eligibility.json` exists — it does not (`find fixtures` shows none), so `eval_gate.py` prints `SKIP eligibility` (`docs/logs/CP20.md:86`, `docs/adr/017-release-gate-thresholds.md:67`). The size gate requires `data/parsed/v1/docs.jsonl.zst`, which is gitignored, so it SKIPs too. The server smoke test requires `data/indexes/v2`, so it SKIPs. The blocking "disk check" measures WSL/Docker VHDs that do not exist on a GitHub runner; it passes by construction there. Net: 2 of 4 named gates are live, and the storage gate is local-only. |
| 16 | A harmful change is blocked by the relevance gate in CI, run 47625558081 (`README.md:47`) | **UNVERIFIED** | No network access was available, and the project's own ADR says the opposite at the time it was written: "The workflow has not run on GitHub (no remote in this environment)" (`docs/adr/017-release-gate-thresholds.md:72`). The repo now has an `origin` remote (`https://github.com/NobleChicken97/trialScope.git`, read from `.git/config`), so the ADR is stale; whether run 47625558081 exists and failed on the demo branch cannot be checked from here. The `harmful-change.patch` and the local pass/fail log are real (`CP20.md:90-105`). |
| 17 | Staging is deployed, HTTPS, on credits, within a $10 budget alarm (`README.md:27`, `:47`) | **UNVERIFIED** | `docs/logs/CP12.md` records a real apply on 2026-12-06 (CloudFront distribution, t3.micro, 25 resources), and `budget.md` records 118.23 USD credits expiring 2027-01-13. No AWS access was allowed for this audit, so current state, uptime and spend are unknown. Note CP12 deployed **index v1** (its stats response says `"index_version":"v1"`), while the local artifacts are v2; whether staging was ever upgraded is unknown. |
| 18 | "Block-Max WAND retrieval" (`README.md:9`) | **OVERSTATED** | True of the **engine** (`crates/engine/src/pruning.rs`, `BlockMaxWand`), which is used by the BEIR evaluator and benchmarks. **Not true of the serving path**: the server has its own `Retriever` (`crates/server/src/search.rs:1372`) implementing document-at-a-time WAND with a single global per-term bound (`term_upper_bound`, `:1290`) and **no block-max index**. `docs/benchmarks/loadtest.md:145` says it explicitly: "the pruning design of `browspriv_engine::pruning`, re-implemented over segment postings". A reader will assume the deployed engine is the one described in the headline. |
| 19 | BM25F ranking over structured trial fields (`README.md:9`) | **VERIFIED** | Server startup log: `BM25F field weights: brief_title=2, official_title=2, summary=1, description=1, conditions=1, interventions=1, eligibility_text=1.5, mesh_conditions=1`. Per-field scoring is in `crates/server/src/search.rs` (`field_contribution`) and configured in `ranking.rs`. |
| 20 | Immutable versions, atomic swap, instant rollback, zero failed requests (`README.md:9`, ADR 015) | **VERIFIED** | `crates/server/src/swap.rs` loads and validates a new `AppState`, then replaces `RwLock<Arc<AppState>>`; in-flight requests keep their snapshot. Tests: `swap_serves_the_new_version_and_keeps_the_old_generation_alive`, `concurrent_readers_never_fail_across_swap_and_rollback`, `failed_reload_keeps_the_old_index_serving`. Drill: 1,500/1,500 HTTP 200 with two swaps under 50 rps (`CP13.md:335-376`), reproducible via `scripts/swap_drill.sh`. |
| 21 | Privacy: zero profile text in logs, caches, disk (`README.md:9`; `docs/privacy.md`) | **VERIFIED** | `MatchRequest` has a redacted `Debug` (`matching.rs:113-135`); the match handler never logs the body; `run_match` builds its search query but calls `search::search`, which does **not** touch the query cache (the cache lives in the HTTP handler only, `routes.rs:446`), so profile-derived text is not cached. The privacy test sends a marker in conditions, medications, labs and notes and asserts absence from response, `Debug`, audit line and every file, plus `cache_len() == 0` (`routes.rs:1652-1692`). I re-read the path and found no contradiction. |
| 22 | Safety wording gate: zero definitive "you are eligible" (`docs/checkpoints.md:61`) | **OVERSTATED (scope)** | `crates/eligibility/tests/wording.rs` scans **five Rust source files in the eligibility crate only**. It does not scan `crates/server/src/routes.rs` (where API strings live), the web UI, or the docs. A definitive phrase added in the server or React layer would pass. The wording constant itself is exact and used, so the product behaviour is probably fine; the *gate* is narrower than advertised. |
| 23 | Reproducible build: two builds give identical checksums (`PRD F1`) | **VERIFIED** | `crates/indexer/tests/index_build.rs:346` `two_builds_are_byte_identical`; `crates/indexer/tests/segment_format.rs:460` and `:490`; `python/tests/test_ingest.py:330` byte-identical rerun. Fixture regeneration reproduces a manifest hash (`CP20.md:64`). |
| 24 | Engine is deterministic and does no network I/O (`README.md:43`) | **VERIFIED** | No `std::net`, `TcpStream`, `reqwest` or `hyper` in `engine`, `indexer` or `eligibility` sources; ties break by document id; determinism tests above. |
| 25 | 39.8% of criteria are unstructured (`docs/limitations.md:46`) | **VERIFIED** | `data/eligibility/v1/manifest.json` → `unstructured.criteria = 53,281`, `rate = 0.398`. Note this is the **v1** parser; v2's rate was never re-materialised. |
| 26 | Open-loop cached p95 0.58 ms at 100 rps (`docs/about.md:34`) | **CORROBORATED** | `docs/benchmarks/loadtest.md:56` and the raw JSON line `p95_ms: 0.5835`, 3,000/3,000 HTTP 200, cache hit 3000/0. This is the cached path only (a 20-query mix that fits the 256-entry cache); the same page gives the uncached numbers honestly. |
| 27 | Full registry "blocked by the storage cap" (`README.md:5`, `limitations.md:11`) | **STALE** | The current ledger **passes**: `bash scripts/disk_check.sh` → `PASS: storage ledger total 14.16 GB is within the 15 GB CI threshold` (run by the auditor). The project's own CP23 conclusion is that the real blocker is **memory**, not disk: 100k needs ~469 MB RSS and extrapolates to 1.45–2.8 GB, over the 1 GB instance; the full-registry cutover was deferred for that reason (`CP23:92-110`). The README headline section no longer says this, but the status line and the limitations page still do. |
| 28 | "Two independent annotators" for the parser labels (`README.md:25`) | **MISLEADING** | They are two **LLM** annotation passes (`llm-annotator-v1`, `llm-annotator-dsv`), as the log header says. "Independent annotators" reads as humans; the README's parenthetical "(LLM-proxy labels, not hand labels)" mitigates it, but the noun choice is doing work the evidence does not support. |
| 29 | Judged evaluation on TREC-COVID, NFCorpus, SciFact (`PRD F3`) | **PARTIAL, disclosed** | Only nfcorpus and scifact exist; `trec-covid.zip` is absent (`docs/benchmarks/lucene-baseline.md:35`). The TREC Clinical Trials limitation was corrected during this audit: it now says the collections are obtainable via ir_datasets and acquisition is planned, so matching is still evaluated only on self-labelled data (`limitations.md:22-31`). Scope gap, disclosed. |
| 30 | "Checkpoints 1–21 substantially complete" (`README.md:5`) | **OVERSTATED** | CP20's staging→production promotion and CP21's dashboards and alerts are not done (`CP20.md:5` says promotion is not covered; `docker/grafana/README.md` says no dashboards are provisioned; no CloudWatch alarms exist). "Substantially" is doing a lot of work. |

### What the claim table says overall

The **measurement claims are mostly real** and often reproducible — that is the strongest part of the project. The **product claims are the weak part**: eligibility quality is proxy-labelled, tuned in-sample, and not deployed; "gates" are partly decorative; and the serving engine is not the engine that was benchmarked. The documentation is candid in the logs and overconfident in the README.

---

## 2. Code-quality findings by component

### 2.1 `crates/engine` — retrieval library (~4,500 lines)

**What it is.** Tokenizer, optional stopwords/Porter, query AST, in-memory inverted index with positions, BM25 and BM25F scorers, four retrieval strategies (exhaustive, MaxScore, WAND, Block-Max WAND), a concept dictionary (Aho-Corasick over a token trie) and a LightGBM text-model evaluator.

**Strengths.**
- Clean, documented layering. Every public item has docs (`missing_docs = warn` plus `-D warnings` in CI), and module docs explain the algorithm, not just the API.
- Exactness is treated as a first-class property. `pruning.rs:841` runs 200 randomized corpora against the exhaustive scorer for all strategies; `:847` is the pre-registered 100,000-query tier, `#[ignore]`d for the normal suite and run by the nightly job / manually (`CP-TEST.md:113-125`). Ties break deterministically by doc id.
- The 100k run found and fixed a real bug: a corrupted segment footer could trigger a 25.7 GB allocation; the reader now bounds `term_count` by section size (`CP-TEST.md:96-110`).
- No `unsafe`, no `TODO`/`FIXME`, one ignored test and it is documented.

**Findings.**
1. **The engine cannot read the production index** (`InMemoryIndex` only; `CP8b.md:110` states it). This is the root cause of the duplication in §2.3: the benchmarked scorer and the served scorer are separate code. The equality test between them is one fixture, tolerance 1e-5 (`search.rs:2500-2520`). *Risk: medium-high; the thing being measured is not the thing being served.*
2. **Two BM25 implementations** (`bm25.rs`, `bm25f.rs`) duplicate IDF/length-normalization logic. Both are tested, but a change to one can silently diverge from the other. *Risk: low-medium.*
3. **Block-Max WAND's value is not demonstrated over plain WAND.** `CP8b.md:139-157`: BMW scores 3,494 docs vs WAND 4,201 over four trial queries (17% fewer) but wall time is "roughly level with WAND"; on random corpora BMW scores only 3.2% fewer than WAND. Versus exhaustive it is ~1.8–1.9× faster. PRD F11 asked for a speedup over both; half is shown. *Risk: low (honest log), but the README headline implies more.*
4. **Hand-rolled Porter stemmer** (`analysis.rs:139-398`) with paper examples as tests. It is empirically validated by the nDCG ablation (Porter closes 57%/76% of the Lucene gap), which is the right way to validate it. *Risk: low.*
5. **`Bm25f` is used only offline and as a test reference** (`beir_eval --bm25f`, and the equality test at `search.rs:2500`); the BEIR gain is within noise; the server's 8-field weights are hand-set, not derived from that CV (`CP8.md:108-112` explicitly says the trial weights "need tuning on trial judgments, not transfer from BEIR"). *Risk: medium for product quality; the claim "tuned by CV" applies to a 2-field BEIR experiment, not the served config.*

### 2.2 `crates/indexer` — segment format and builder (~5,500 lines)

**What it is.** External-memory builder that flushes sorted posting maps into immutable segments; VByte postings plus three measured alternative codecs; attribute columns; CRC-32; versioned manifest; mmap'd reader.

**This is the best-engineered part of the repo.**
- Read-only `mmap` with a written safety argument, and `madvise(MADV_DONTNEED)` on the header/dictionary/footer pages after parsing so only the postings section stays resident (`segment_reader.rs:133-168`). That is a subtle, correct optimization most projects never reach.
- Format versioning is enforced, not aspirational: `FORMAT_VERSION = 3`, `OLDEST_READ_VERSION = 2`, unknown versions refused (`segment.rs:68-74`); v2 files remain readable without block stats.
- Crash/corruption handling is tested aggressively: 100 random segments, 10 bit flips each plus four truncations each, all must be clean errors (`segment_format.rs:490`); a corrupted term count is a regression test.
- Determinism: `two_builds_are_byte_identical` (`index_build.rs:346`), deterministic fuzz.
- Codec alternatives are implemented as **scalar code with SIMD-compatible layouts**, and ADR 008 says so. BitPacked is 22% smaller but ~2× slower to decode; VByte stays the default. Honest and well argued.

**Findings.**
1. **"Resumable" is false.** `crates/indexer/src/lib.rs:4` and `docs/PRD.md:179` claim a resumable build. `IndexBuilder::create` deletes existing segment directories and starts over (`builder.rs:192-210`); there is no checkpoint or resume path anywhere (`grep resume` finds nothing). *Risk: low technically, medium for trust — this is exactly the kind of claim an interviewer will ask about.*
2. **The index manifest is not self-describing.** `data/indexes/v2/index.manifest.txt` records counts, per-field lengths, segment CRCs and `positions=1`, but **not** the analysis config (Porter on/off), k1/b, field weights, parser/schema/ontology versions, or the SHA-256 of the input store. PRD design principle 10 says "every parameter affecting results lives in config recorded in the index manifest" (`PRD.md:364`). It does not. You cannot prove from an index directory which ranking configuration produced a score. *Risk: medium for reproducibility and incident analysis.*
3. **Builder memory is bounded by posting count, not bytes.** `memory_postings = 2,000,000` is a count; actual memory depends on term/position sizes. CP23 measured 208 MB peak at 100k, so it is fine in practice, but the "configurable memory bound" is indirect. *Risk: low.*
4. **`expect()` in codec/segment code** is all `try_from(...).expect("fits u32")` on values that are structurally bounded; acceptable. No production `unwrap` on fallible I/O. *Risk: low.*
5. **No dead code or TODO markers.** `#[allow(dead_code)]` is absent; clippy pedantic is enforced. *Credit.*

### 2.3 `crates/server` — HTTP serving (~12,400 lines)

**What it is.** axum 0.8 router; search/explain/match/trial/suggest/stats/metrics/admin; BM25F scoring over segment postings; WAND; query cache; token-bucket limiter; JSON logger; Prometheus registry; hot index swap.

**Strengths.**
- The swap design is genuinely good: `RwLock<Arc<AppState>>`, one `Arc` clone per request, cache inside the generation, failed reload keeps serving, old generation freed when the last request drains (`swap.rs:1-30`, tests).
- The record store is a smart fix for the memory problem: decompress once into an unlinked sidecar plus an 8-byte-per-doc offset table; O(1) detail reads; a streaming fallback (`records.rs:1-20`). RSS dropped 66% at 100k (`CP23:190-216`).
- Error taxonomy is explicit (`StateError`, `SearchError`, `RecordError`, `RankingError`, `RulesError`) with `source()` chains. No `.unwrap()` on fallible paths in production code except `try_from` conversions.
- Tests are substantive: 143 unit tests, plus 6 integration tests including a 2,000-request deterministic HTTP fuzz (`http_fuzz.rs`), startup corruption, OpenAPI/router agreement, and the privacy test. The fuzz allows only six statuses and asserts the safety field on every JSON body.
- The query parser never fails and degrades predictably; the 512-char cap bounds work.

**Findings (ordered by risk).**

1. **HIGH — the serving retrieval path is a second implementation and is O(posting-list) per query.** `Retriever` materializes every term's postings into per-field `Vec<(u32,u32)>` on every request (`search.rs:1105`, `:1413`), computes the upper bound by scanning the entire posting list (`term_upper_bound`, `:1290`), and sorts cursors on every pivot iteration (`:1517-1530`). There is no block-max index. Consequences: per-query allocation and CPU proportional to document frequency, and a large gap between warm and cold latency (0.4 ms vs 10.5/25.5 ms in `loadtest.md`). At 9k this is fine; at 100k–600k with common terms it is the scaling wall, and it is also why the server cannot reuse the engine that was benchmarked.
2. **HIGH — CPU-bound search runs on the async runtime.** Handlers call `search::search`/`run_match` directly; the only `spawn_blocking` in the crate is the admin reload (`routes.rs:696`). A 10–100 ms retrieval occupies a tokio worker; there is no admission control or request queue. At 50 rps cache-cold the system still meets p95 (26 ms), so this is not currently failing, but it is the mechanism by which a latency spike becomes a stall. Fix: a bounded blocking pool (`spawn_blocking` or a dedicated rayon pool) plus per-route concurrency limits.
3. **HIGH — rate limiting is keyed on the direct peer address, which is CloudFront's IP in production.** `peer_ip` uses `ConnectInfo` and deliberately ignores `X-Forwarded-For` (`routes.rs:830`, `rate_limit.rs:1-20`). Behind CloudFront, every viewer at an edge shares that bucket, so the effective limit is a global ~20 rps (burst 40). This is a correctness/availability issue for the deployed topology, not just a hardening nicety. The privacy rationale is sound, but the deployment needs a trusted-proxy mode (CloudFront signed header or a known prefix list) rather than a global bucket.
4. **MEDIUM-HIGH — `/metrics` is unauthenticated and the deployment exposes it publicly.** `metrics_handler` is public by design, and the module comment assumes a private network (`metrics.rs:20-28`). The committed Terraform SG opens 8080 to `0.0.0.0/0` (`infra/envs/staging/main.tf:19`; same default in prod and in `modules/compute/variables.tf:30`), and the instance has a public IP. So `/metrics`, `/api/v1/stats` and the admin endpoint (when a token is set) are reachable in plaintext at the instance IP, bypassing CloudFront. CP12 documents the open SG as a "tradeoff" because the API has no auth-sensitive endpoints; `/metrics` and the admin token make that rationale stale.
5. **MEDIUM — no security headers anywhere.** The router adds only timeout and observability layers (`routes.rs:389-402`); CloudFront has no response-headers policy (`infra/modules/cdn/main.tf`, no `response_headers_policy`). No CSP, HSTS, `X-Content-Type-Options`, `Referrer-Policy` or `Permissions-Policy`. The frontend escapes output correctly (see §2.7), so this is defence-in-depth, but a public product should ship it.
6. **MEDIUM — 500 responses echo internal error text.** `server_error(&error.to_string())` is used for search, match, trial and reload failures (`routes.rs:900-915` and call sites). I/O errors include paths; reload errors include the filesystem layout. Low exploitability, but it leaks internals and is easy to fix with a generic client message plus a request-id log.
7. **MEDIUM — stream record mode is unusable for search, and that is undocumented.** Measured on the same index: default (indexed sidecar) 0.95–1.62 ms per uncached search; `BROWS_PRIV_RECORD_MODE=stream` 0.43–0.81 **seconds** per search (Appendix A.1), because each of the top-k snippets re-decodes the compressed store up to the wanted record. CP23 documents the stream penalty for the trial-detail endpoint (54.7 ms p50) but not for search, and the code advertises it as the low-disk fallback (`records.rs:10-18`). Either make snippets read through an offset table in stream mode or label the mode "detail-only".
8. **MEDIUM — observability is a metrics endpoint, not observability.** The registry has request counts, a duration histogram, cache hits/misses, rate-limited count, search/match counts, index version and RSS — good. It has **no stage latencies** (parse/retrieve/rerank/eligibility/snippet), which PRD 15.6 names explicitly, and no tracing. `/metrics` is not scraped by the shipped Prometheus config (`docker/prometheus.yml:4-7` still says the endpoint does not exist), Grafana has no dashboards, and there are no alerts.
9. **LOW — `seen_terms` dedupes by term text, ignoring field scope.** `search.rs:1433`: `title:cancer condition:cancer` drops the second spec, losing its field restriction and `required` flag. Rare, but a semantic bug in the query language.
10. **LOW — SIGTERM is not handled.** `main.rs:140-141` uses `tokio::signal::ctrl_c()`; systemd `stop` sends SIGTERM, which terminates without the graceful-shutdown path. One line with `tokio::signal::unix`.
11. **LOW — `suggest` blocks the reactor for ~0.6 s on first use** while loading the concept dictionary (`suggest.rs`, `CP13.md` addendum). Move it to `spawn_blocking` or preload at startup.
12. **LOW — module size.** `search.rs` 3,003 lines, `routes.rs` 2,066, `state.rs` 1,120, `profile.rs` 1,082. There are no submodule boundaries inside `search` (retrieval, scoring, snippets, explanations, filters all in one file), which makes review and ownership hard.
13. **LOW — stale crate docs.** `server/src/lib.rs:12-18` says "implemented so far ... checkpoints 13 and 17" and omits swap, suggest, metrics, reranking and logging, all of which exist.

**Test assessment.** Good unit and integration depth for the mechanics; weak on the *product* path. There is no test that the HTTP `/api/v1/search` ranking matches a reference ranking on a judged query set, no load test in CI, and the fuzz is fixed-seed rather than coverage-guided. The 100k differential is `#[ignore]`d and the nightly job skips when `data/` is absent (always, on a fresh runner).

### 2.4 `crates/eligibility` — rule model and matcher (~2,000 lines)

**What it is.** `Criterion`/`RuleSet`/`Slots`, `PatientProfile`, three-valued evaluation (`Satisfied`/`Violated`/`Unknown`), trial verdicts, and an explanation renderer.

**Strengths.**
- The three-valued model and the "unknown never excludes" bias are the right product decision for a medical-adjacent tool, and they are documented with a verdict table in `matcher.rs:1-46`.
- Only one affirmative sentence exists (`MAY_BE_ELIGIBLE_WORDING`), and wording tests pin it.
- Property tests are meaningful: adding a satisfied inclusion cannot worsen the verdict; an empty profile is never likely-ineligible without a violation; reordering criteria preserves the verdict (`tests/properties.rs`).
- `Debug` redaction and the no-serialization design keep privacy decisions in one place.

**Findings.**
1. **HIGH — 66% of the served criteria can never be decided.** `evaluate_criterion` handles Age, Sex, Condition, Medication, LabValue, PerformanceStatus, Pregnancy; **Stage, PriorTreatment, Comorbidity, Procedure, Lifestyle, Consent and Other always return `Unknown`** (`matcher.rs:195-217`). In the deployed v1 rule distribution those kinds total **88,057 of 133,879 criteria (65.8%)**. The verdict table then makes "possibly eligible" the default for any trial with more than two unknowns. CP17's own runs show the effect: one profile produced `0 likely / 20 possibly / 0 ineligible` (`CP17.md:139-140`). This is the single biggest gap between the product's promise ("matches a patient profile and explains why") and what it does.
2. **HIGH — condition and medication matching is exact token coverage, not concept matching.** `evaluate_terms` (`matcher.rs:377-420`) requires the criterion's token sequence to be covered by one profile entry, and treats everything else as unknown. "breast cancer" does not match "breast carcinoma"; "metformin" does not match "Glucophage". The parser has an ontology, but the matcher does not use synonyms or codes. The conservative failure mode is safe (unknown, not violated), but it makes `likely_eligible` almost unreachable.
3. **MEDIUM — the rule schema exists in three places with no contract test.** Python writes the JSON (`eligibility_parser/cli.py`), the server re-declares it as serde mirrors (`rules.rs:24-90`), and the eligibility crate owns the types with no serde. The `labs` field was added to the parser and defaulted in the server exactly because of this. There is no shared JSON Schema or generated type; drift is caught only by integration tests that happen to cover a field.
4. **LOW — `MatchConfig::max_unknown_for_likely = 2` is a magic constant** with no calibration against user expectations; for trials with 15–20 criteria it is almost always exceeded.
5. **LOW — explanations are good but do not prioritise.** They list every criterion and unknown in source order. For a user, "which missing fact would change the verdict" is the useful question; the model has enough information to answer it but does not.

### 2.5 `crates/tools` — benchmark and inspection binaries (~2,000 lines)

**Strengths.**
- `beir_eval` is a real evaluation harness (TREC runs, analysis switch, BM25/BM25F), and `rerank_eval` shares the **same** LightGBM tree evaluator the server uses (`engine::rerank`), which is the right boundary.
- `loadgen` is a dependency-free, open-loop generator (fixed arrival schedule, one keep-alive connection per worker, queue-wait reported separately). Avoiding coordinated omission is a detail most homegrown load tests miss.
- `build_index` writes a deterministic manifest and streams the store.
- `filter_bench`/`weight_bench` produced the pre/post-filter and field-weight evidence.

**Findings.**
1. **`trial_search` does not search the built index.** It streams `docs.jsonl.zst` and builds an in-memory index per invocation (`trial_search.rs:1-20`, `:67-79`). For 9k that is a demo; it cannot answer "does the on-disk index work" and it duplicates the tokenization path.
2. **No `cargo-fuzz` targets** despite `docs/PLAN.md:74` listing cargo-fuzz as a tool. The "fuzzing" is fixed-seed LCG loops in tests (good for reproducibility, not for coverage).
3. **Bench binaries live in the server crate** (`server/src/bin/{weight_bench,filter_bench}.rs`), which mixes measurement code into the serving crate and adds build time to every server build (they are `--all-targets` in CI). Minor.

### 2.6 `python/` — offline pipeline (~10,700 lines)

**`ingest` (strong).** Streaming parser, partial dates, age-unit normalization, explicit `ParseStats` for every skip, canonical JSON, zstd store, per-file SHA-256 and an input SHA-256 in the manifest, byte-identical rerun test, 10,000-line fuzz with a per-line oracle, property tests. This is production-quality batch code. One documented edge: `--max-field-chars 0` can emit `""` where the schema says "never empty" (`CP-TEST-PY-WEB.md:134-140-175`), pathological only.

**`eligibility_parser` (good code, weak evidence).**
- 2,900 lines of rule-based segmentation/classification/slots; 186 tests; negation scope, ontology concepts, calibration table, CLI store writer. The code is organised and typed.
- **Calibration is in-sample.** The table is derived from the same 1,644 rows it is scored on; the log says so, the README does not.
- **The label protocol inflates scores.** `python/labeling/evaluate.py:1-20` treats a blank field as "the parser is right" (pre-annotation correction). An annotator who simply does not check a field is scored as agreement.
- **`PARSER_VERSION` was not bumped for v2** (`parser.py:38` still `"1.0.0"`). A regenerated v2 store would carry the same version string as v1, so the manifest cannot tell them apart. This is a data-lineage bug, not a style issue.
- The docstring and report strings still say "human labels" (`evaluate.py:1`, `:387`, `:524`) although the labels are LLM output. That is the kind of thing a reviewer will treat as a credibility problem even though the logs disclose it.

**`ranker` (honest, narrow).** LightGBM LambdaMART, 11 features, 5-fold topic CV, feature-parity unit test, model parity 2.7e-15 across 200 pairs, transfer experiment negative in both directions, and the log says the nfcorpus gain is noise. Good. Caveats: early stopping on the held-out fold (mild optimism), trained on both collections at once, and the **feature-assembly** parity between Python and Rust is a hand-computed unit test (`engine/rerank.rs:743`), not an end-to-end comparison over exported candidates. The latter is a real risk if features change.

**`labeling` (tooling fine, data weak).** CSV round-trip, kappa edge cases, dispute handling; but no human labels, no adjudication, and the two annotators are LLM passes. The kappa utilities are tested; the kappa that matters (human vs human) does not exist.

**`eval` (solid).** nDCG/MRR/recall implemented once, tested against an independent brute-force reference (31 tests), documented formula. No `pytrec_eval` dependency, which is a deliberate simplification; the same script produced both sides of the Lucene comparison, so the comparison is internally consistent.

**`nlp` (untested surface).** `ontology.py` (435 lines) and `expand_queries.py` (175 lines) build the MeSH/RxNorm tables and query expansions. There is **no `test_nlp.py`** and no test file importing `nlp`; the coverage is indirect at best. These modules produced artifacts the server loads (`ConceptDictionary`), so a bug here changes ranking. This is the largest untested Python surface.

**`bench` (empty).** Declared as a package in `python/pyproject.toml` but contains only `__init__.py` (0 lines). Dead package.

### 2.7 `web/` — React frontend (~7,500 lines, 20 test files)

**Strengths.**
- Minimal dependency surface: React 18, Vite 5, no router, no state library, no CSS framework. A hand-written hash router keeps static hosting trivial.
- Accessibility is real, not claimed: axe scans on every major surface, keyboard tests for tab order, skip link, modal focus trap and restore, `aria-expanded`/`aria-controls` wired only when the panel exists, status conveyed by text/glyph not colour. CP25 records one baseline violation and its fix.
- XSS handling is correct: `renderSnippet` splits on `<mark>` and renders React text nodes, never `dangerouslySetInnerHTML` (`web/src/lib/snippet.tsx`), with injection tests.
- Typed API client with a documented contract; URL state and export (JSON/CSV/TREC) tested.

**Findings.**
1. **MEDIUM — the production build is not reproducible from the deploy runbook.** `API_BASE` defaults to `http://localhost:8080` (`web/src/api.ts:15`); the deployed bundle must be built with `VITE_API_BASE=""` to produce same-origin `/api/...` URLs. The current `dist` is correct (no `localhost:8080` string), but `docs/runbooks/deploy.md:25` says only `npm run build`, and `web/README.md` documents the default as localhost. A redeploy following the runbook would ship a site that calls the viewer's localhost. Fix: commit `.env.production` with `VITE_API_BASE=` or make the default same-origin.
2. **MEDIUM — no E2E/browser tests.** Everything is jsdom; jsdom cannot compute layout, so colour contrast and target size are "manual" (`CP25-a11y.md`). No Playwright, no visual regression, no real-browser smoke. For a three-page app this is acceptable, but it is not "tested in a browser".
3. **LOW-MEDIUM — no CSP/meta referrer policy**, and the app has no error boundary that catches a render crash (the API error states are handled, not React errors). No `Content-Security-Policy` meta and no CloudFront header policy.
4. **LOW — `k` is capped at 100 and there is no pagination UI.** Search returns at most 100 results with no "next page"; export supports up to 1,000 via TREC/CSV but the UI does not expose paging. Fine for a demo, a product gap.
5. **LOW — test files mix `.test.ts` and `.test.tsx` for the same module** (`router.test.ts` and `router.test.tsx`), and the suite is run only in jsdom. Cosmetic.

### 2.8 `infra/`, `docker/`, `scripts/`, CI

**Strengths.**
- Terraform is readable and deliberately small: VPC with IGW only (no NAT/ALB/EKS), one instance, IMDSv2 required, encrypted gp3 root, no key pair, SSM-only access, private buckets with OAC, SSE, public-access blocks, S3+DynamoDB remote state. That is a coherent free-tier design (ADR 016).
- Dockerfiles are multi-stage, non-root (uid 10001 / nginx user), with health checks and pinned minor tags. Compose binds to 127.0.0.1 only and includes Prometheus/Grafana.
- `scripts/disk_check.sh` and `disk_report.sh` are a real ledger with a single source of truth; I ran it: 14.16 GB, PASS.
- `scripts/swap_drill.sh` exercises the swap under load and asserts the served version before/between/after; the log shows 1,500/1,500.
- `scripts/refresh_and_swap.sh` + `refresh_registry.py` implement incremental refresh with pointer flip, health checks and automatic rollback. This is new (Dec 8–9) and is the most production-like piece of the data plane.

**Findings.**
1. **HIGH — network exposure.** `0.0.0.0/0` on 8080 in staging **and prod defaults**, HTTP-only origin, public IP, no WAF, no TLS at origin. CloudFront terminates TLS for browser traffic, but anyone with the instance IP reaches the API (and `/metrics`) in plaintext. The tfvars comment "Narrow this once the API is behind CloudFront" is stale: it already is. Fix: SG ingress from the CloudFront managed prefix list only, or move the origin to a private VPC origin / internal ALB.
2. **HIGH — no backups.** `infra/modules/storage/main.tf` enables SSE and public-access blocks but **no versioning and no lifecycle rules** for the site or artifacts buckets. The tfstate bucket is versioned (CP12), the artifacts are not. Recovery from an accidental delete or a bad publish is "rebuild from source", which requires the raw snapshot (gitignored, local only) and ~1–5 minutes of build. There is no backup runbook. Fix: enable versioning + a 30-day noncurrent-version lifecycle on the artifacts bucket, and document the RTO/RPO (rebuild-from-source is a legitimate RPO=0 strategy only if the raw snapshot is durable somewhere).
3. **HIGH — no alarms and no log pipeline.** `infra/modules/monitoring/main.tf` creates a log group and a budget; it creates **no CloudWatch alarms** (5xx, p95, disk, instance status, certificate). The systemd unit has no `StandardOutput=` and no CloudWatch agent is installed, so the log group receives nothing despite the IAM policy granting `logs:PutLogEvents` (`compute/main.tf`). Pruned logs are the only logs. Fix: install the CloudWatch agent (or `StandardOutput=journal` + agent), add four alarms, and wire the budget notification to an actual endpoint (currently `budget_alert_emails` defaults to empty).
4. **MEDIUM — secrets management is aspirational.** The admin token is read from an environment variable (`swap.rs:30`); nothing reads SSM. The rotate-secrets runbook says "The server has no secrets today", which is false once the admin endpoint is enabled. The human CLI principal holds account-wide administrative permissions, which is a much bigger risk than anything in the app. Fix: SSM SecureString + instance role, MFA on every human principal, and a scoped deploy role.
5. **MEDIUM — CI does not build or validate infrastructure or images.** No `terraform fmt/validate/plan`, no `docker build`, no Trivy, despite PRD 15.5 naming all three (`grep` over `ci.yml` finds none). The infra has never been validated in CI (`infra/README.md` says Terraform is not installed in the dev environment). Prod is an unexercised copy of staging.
6. **MEDIUM — the "blocking" storage gate is local-only.** On `ubuntu-latest` there is no `/mnt/c`, so the VHD categories are 0; the ledger is repo+target+node_modules, far under 15 GB. It passes by construction. The gate is meaningful on the author's laptop (where it currently passes at 14.16 GB) and meaningless in CI.
7. **LOW — Docker supply chain.** `node:18-alpine` in the web image (Node 18 reached upstream EOL in 2025-04; CI uses Node 22), `nginx:alpine` floating, no digest pinning (documented as a follow-up), no image scanning. Python requirements are exact-pinned but unhashed.
8. **LOW — monitoring config contradicts the code.** `docker/prometheus.yml:4` says the server "does not expose /metrics yet" and leaves the scrape job commented out; the endpoint has existed since CP21. Grafana has no provisioned dashboards.
9. **LOW — account ID in public resource names** (`browspriv-<ACCOUNT_ID>-*`). Not a secret, but unnecessary exposure in a public portfolio repo.

### 2.9 Documentation and evidence set

**Strengths.** 18 ADRs, a PRD with acceptance criteria, per-checkpoint logs with commands and raw output, benchmark pages with methodology and artifacts, runbooks, an OpenAPI spec checked against the router, and a safety/privacy policy that maps to tests. The *logs* are unusually candid ("where the reranker loses", "the labels are LLM", "the workflow has not run on GitHub").

**Findings.**
1. **HIGH — `docs/limitations.md` is materially stale and contradicts the README.** It says reranker scifact +0.0166 and "cross-collection transfer is not measured" (lines 39-42) — both superseded by CP19-v2 (+0.0339, transfer measured negative). It says memory is "~122-188 MB at 9k" and full-registry behaviour "TBD" (lines 64-65) — CP23 measured 102 MB and 469 MB. It says p50/p95 under load are TBD (line 63) — `loadtest.md` has full tables. It says the accessibility audit is TBD (line 79) — CP25 exists. It also still says the full registry is blocked by the storage ledger (lines 9-12) when the ledger passes and CP23 says memory is the blocker. One item was corrected during the audit: TREC Clinical Trials is now correctly described as obtainable via ir_datasets (lines 22-31).
2. **MEDIUM — ADR 015 contradicts itself.** The Decision says the pointer is a symlink and the swap is "repoint, restart" (lines 19-24); the Consequences say the swap is hot via `POST /admin/reload` and `RwLock<Arc<AppState>>` (lines 41-44). The hot swap is what the code does; the decision section was not updated.
3. **MEDIUM — ADR 017 is stale about CI.** It says the workflow has never run on GitHub (line 72), while the README links a run. One of them is wrong; the ADR predates the remote.
4. **MEDIUM — `Cargo.toml:23` claims the engine keeps SIMD "behind a small isolated module with SAFETY comments".** There is no SIMD module and no `std::arch` anywhere. The only `unsafe` is the indexer's mmap/madvise and a test-only allocator. The comment is simply false.
5. **MEDIUM — `docs/about.md` is partly stale.** It was updated during the audit to the v2 reranker numbers, but its "What I would do next" still says "unblock the full-registry snapshot (compact the virtual disks)" (wrong blocker), "measure cross-collection transfer" (done, negative) and "publish the accessibility audit" (done). It is linked from the README as the project summary.
6. **MEDIUM — the new `docs/benchmarks/summary.md` mislabels the headline retrieval run.** It says "nDCG@10, nfcorpus, ours (BM25F, Porter) | 0.3091"; the run is plain BM25 over `title + text` (`beir_eval` without `--bm25f`). The number is right, the label is not, and this file is now the claimed source of truth.
7. **MEDIUM — `docs/checkpoints.md` says the full registry is blocked by the storage cap** and records a 14.48 GB ledger exception; the current ledger is 14.16 GB and CP23 says memory is the blocker. The checkpoint map's "decisions log" is out of date.
8. **LOW — `docs/PLAN.md` checkboxes are all unticked**, although most items are done. Progress tracking lives in the logs and checkpoints instead, so the plan reads as unstarted.
9. **LOW — `docker/compose.yaml` and `docker/server.Dockerfile` default to `data/indexes/v1`**, while the current index is v2. A fresh `docker compose up` mounts a directory that may not exist.
10. **LOW — the new claims check is circular by construction.** `scripts/claims_check.py` accepts a number if it appears anywhere under `docs/logs/` or `docs/benchmarks/`, and the new `docs/benchmarks/summary.md` lives under the latter. README and summary agreement passes without touching a measurement. It is a useful anti-amnesia device; it is not a verification.

---

## 3. Gaps versus a production-grade system

| Area | What exists | What is missing | Severity |
|---|---|---|---|
| **Observability** | Custom Prometheus registry (`/metrics`): request counts, duration histogram, cache hit/miss, rate-limited, search/match counts, index-version label, RSS gauge. JSON access logs with request IDs. | Stage latencies (parse/retrieve/rerank/eligibility/snippet); tracing/span propagation; log shipping (CloudWatch group exists, nothing writes to it); dashboards; alerts (5xx, p95, disk, instance, cert); SLOs/error budgets; synthetic probes. | **High** |
| **AuthN/AuthZ** | Bearer admin token for `POST /admin/reload`; constant-time comparison; disabled when unset. Public read API. | No user accounts, API keys, quotas or scopes. `/metrics` and `/api/v1/stats` are public. No RBAC, no audit log of admin actions beyond one log line. | **High** (for a public product) |
| **Multi-tenancy** | None (single tenant by design). | No tenant isolation, per-tenant indexes or quotas. Fine for v1; a blocker if the expansion plan adds customers. | Medium (future) |
| **Data lifecycle** | Incremental refresh (`refresh_registry.py`), versioned index directories, pointer flip with rollback, `CURRENT` pointer. | Retention policy for old index versions; automated cleanup; deletion/takedown workflow (privacy contact is "TBD"); no tombstone handling for withdrawn trials beyond "the refresh replaces the record". | **High** |
| **Schema migrations** | Segment format v3 with v2 read support and refusal of unknown versions; document store and rules store have format versions; manifests with checksums. | No migration tooling or migration tests; parser version not bumped for v2; rules schema duplicated in three languages; no schema registry. Upgrading a field means a full rebuild with no compatibility test. | Medium |
| **API versioning** | `/api/v1` path prefix; OpenAPI 3.1 spec; contract test for paths/methods/safety; `format=trec|csv` export. | No deprecation/sunset policy, no version negotiation, no field-level contract test (TS types, OpenAPI schemas and Rust structs can drift). `k` capped at 100, no cursor/offset pagination. | Medium |
| **Dependency management** | 75 crates in `Cargo.lock`; `cargo audit` + `cargo deny` (licenses/bans) in CI; exact Python pins; npm lockfile + `npm audit` (prod blocking); cargo-deny forbids wildcards. | No Renovate/Dependabot; no hashed Python lock; no SBOM; no image scanning; no digest pinning; Node 18 in the web image (EOL); mypy explicitly unenforced (78 errors). | Medium |
| **Secrets** | Secret-pattern scan in CI; admin token from env; runbook for rotation; no secrets in the repo. | No Secrets Manager/SSM integration in code or Terraform; token passed via environment on a box reachable over plaintext; the human CLI principal holds account-wide admin permissions. | **High** |
| **Backup / restore** | Rebuild-from-source is documented (`rebuild-index.md`, `refresh-snapshot.md`); tfstate bucket versioned. | No S3 versioning/lifecycle for site or artifacts; no EBS snapshots; no tested restore drill; raw snapshot is local-only (gitignored) so "rebuild" depends on a file that is not backed up. | **High** |
| **Cost controls** | AWS Budgets alarm ($5 staging / $10 prod) with 80%/100% notifications; free-tier plan recorded; credits expiry recorded (2027-01-13). | No budget **action** (stop/notify Lambda), no anomaly detection, no per-service cost tags beyond `Project`/`Env`, no cost-per-request metric, no review cadence. Credits expiring is an operational cliff. | Medium |
| **SLOs / availability** | `/healthz` liveness; systemd `Restart=always`; single instance; best-effort stated in the PRD. | No SLO, no error budget, no readiness vs liveness split, no multi-AZ, no failover, no graceful SIGTERM, no capacity plan. | Medium |
| **Security hardening** | IMDSv2, no SSH, SSM-only, encrypted root, private buckets, OAC, input caps, timeouts, rate limits, parameterized queries (no SQL), React escaping. | SG open to the world on 8080; HTTP origin; no WAF/Shield Advanced; no security headers/CSP; `/metrics` public; 500s leak internal paths; no pen test; no dependency SBOM; no container scan. | **High** |
| **Privacy / compliance** | In-memory-only profiles, redacted Debug, no profile in logs/cache/disk, content warning, privacy page, ADR 018, tests. | No retention/deletion policy for logs (no logs shipped, so moot), no DPA/privacy contact (TBD), no cookie/consent surface (none needed), no incident-response plan, no data-processing register. | Medium |
| **Accessibility** | axe scans, keyboard tests, focus management, colour-independent status, manual contrast check; one real violation found and fixed. | No screen-reader (NVDA/VoiceOver) pass, no browser zoom/reflow test, no automated contrast in a real browser, no reduced-motion audit. | Low-Medium |
| **Testing / QA** | 383 Rust test fns + 16 doctests, 362 Python tests, 139 web tests; property tests, fuzz loops, corruption tests, OpenAPI contract test, privacy test, 100k differential. | No coverage measurement; no mutation testing; no E2E/browser tests; no served-path relevance test; no load test in CI; fuzz is fixed-seed; no chaos/failure injection on the deployed topology. | Medium |
| **Deployment** | Terraform modules, staging/prod envs, remote state with locking, runbooks, manual SSM artifact sync, systemd unit. | No CI deploy (by design: "no secrets, no deploy" in `ci.yml`), no OIDC role, no blue/green, no canary, no automated smoke test after deploy, no rollback automation beyond pointer flip, no environment parity test. | Medium-High |
| **Documentation** | PRD, plan, 18 ADRs, checkpoints, logs, benchmarks, runbooks, OpenAPI, safety/privacy; a new claims table and token-presence check. | Drift (limitations, about, ADR 015/017, Cargo comment, prometheus config, compose paths); the claims check verifies token presence, not measurement; test counts were removed rather than derived. | Medium |

---

## 4. The ten highest-value technical debts, ranked

Each item states why it matters, the evidence, a concrete fix, and a rough effort.

### 1. Eligibility is the product's differentiator, and it is neither measured nor deployed
**Why it matters.** The search engine is good, but "parses criteria and matches a patient profile" is what makes this more than another BM25 demo. Today the deployed rules are parser v1, the headline F1 is v2 on LLM labels, and 66% of criteria can never be decided. A reviewer who tests the match page will see mostly "possibly eligible" and little signal.
**Evidence.** `data/eligibility/v1/manifest.json` (`parser_version 1.0.0`, confidence `{0.3,0.6,1.0}`, no `labs`); v2 log `CP14-16-parser-v2.md`; `matcher.rs:195-217`; criterion-kind totals from the manifest; CP17 run `0 likely / 20 possibly`.
**Fix.** (a) Regenerate the rules store with parser v2 and bump `PARSER_VERSION` to `2.0.0`; (b) hand-label 75–100 trials (the plan already targets this) and commit `fixtures/judged/eligibility.json`, then make the gate fail-closed; (c) add a matching tradeoff evaluation (false-exclusion vs coverage) on judged profiles; (d) implement the missing kinds in priority order — prior treatment, procedure, comorbidity — and add synonym/code matching for conditions and drugs.
**Effort.** 2–4 weeks; (a)+(b) is 2–3 days and changes the credibility of the whole project.

### 2. The deployment exposes a plaintext API and unauthenticated metrics to the internet
**Why it matters.** This is the difference between a demo and something safe to link publicly. One open port exposes the operational surface (metrics, stats, admin) and makes the deployment's security posture much weaker than the app's design suggests.
**Evidence.** `infra/envs/staging/main.tf:19` and `infra/modules/compute/variables.tf:30` default `0.0.0.0/0`; `compute/main.tf` ingress 8080; `metrics.rs:20-28` assumes private; CP12 documents the open SG as a tradeoff.
**Fix.** Restrict 8080 to the CloudFront origin-facing managed prefix list (or put the origin in a private subnet with CloudFront VPC origins / an internal ALB); require TLS at the origin; put `/metrics` behind the admin token or a separate listener; add a CloudFront response-headers policy (CSP, HSTS, `X-Content-Type-Options`, `Referrer-Policy`); read the admin token from SSM; enable MFA on the human CLI user and stop using AdministratorAccess for deploys.
**Effort.** 2–5 days, mostly Terraform.

### 3. "Release gates" are partly decorative
**Why it matters.** The project's core selling point is "measured, gated, reproducible". If two of the four named gates skip on every clean checkout, the strongest asset becomes a liability under scrutiny.
**Evidence.** `fixtures/judged/eligibility.json` absent → `SKIP eligibility`; `data/` gitignored → size and server-smoke steps skip; storage gate has no VHDs on a runner. The new `claims_check.py` is a step forward but only checks token presence in docs (see claim #14). The earlier README test-count row was removed mid-audit rather than corrected; it had never matched a run.
**Fix.** Commit a ~2 MB parsed store (or generate it in CI from the committed raw sample) so the size and smoke gates run; make the eligibility gate fail-closed once the fixture exists; run the relevance gate on the served HTTP ranking path, not only `beir_eval`; strengthen `claims_check.py` to compare each headline number to a source *command* result (`du -sb`, manifest JSON, `cargo test -- --list`), not a token in another doc; run the workflow once and link the actual run.
**Effort.** 2–3 days.

### 4. The serving engine is a second implementation of the ranking that is evaluated
**Why it matters.** Every relevance number describes `beir_eval` over `InMemoryIndex`; every user experiences `Retriever` over segments. They are different code with one equality test on one fixture. The server's version is also the one that allocates and scans whole posting lists per query.
**Evidence.** `engine/lib.rs` has no segment reader; `CP8b.md:110` says the reference index "cannot read segment files"; `search.rs:1105/1290/1372/1413/1517`; `loadtest.md:145` calls it a re-implementation; the equality test is `search.rs:2500-2520` on a 200-trial fixture.
**Fix.** Move a `SegmentIndex` into the engine (or a shared `ranking` crate) implementing the same scoring trait as `InMemoryIndex`; delete the server's duplicate scorer; add block-level max scores to the term cursor; add an HTTP-level relevance test that runs the judged fixture through `/api/v1/search` and compares nDCG to the offline number; move search to a bounded blocking pool.
**Effort.** 2–3 weeks; the highest-leverage architectural change.

### 5. Observability stops at a metrics endpoint
**Why it matters.** You cannot operate what you cannot see. The project ships a log group that receives nothing and a Prometheus config that does not scrape the server.
**Evidence.** `metrics.rs` has no stage timings; `monitoring/main.tf` has no alarms; `user_data.sh.tftpl` has no log shipping; `docker/prometheus.yml:4` says `/metrics` does not exist; Grafana has no dashboards.
**Fix.** Ship journald→CloudWatch (agent or `StandardOutput`), add alarms for 5xx rate, p95, disk, instance status and certificate; provision three Grafana dashboards as code (overview, latency breakdown, release history); add stage timings to the histogram labels or separate metrics; define one SLO (e.g., 99% of searches < 100 ms over 28 days) and alert on burn.
**Effort.** 3–5 days.

### 6. No backup or lineage for the only published artifacts
**Why it matters.** The index and rules are the product. They live in S3 without versioning and can be regenerated only from a raw snapshot that is gitignored and local. An accidental `--delete` or a bad publish is unrecoverable without the laptop.
**Evidence.** `infra/modules/storage/main.tf` has SSE and public-access blocks but no `aws_s3_bucket_versioning`/lifecycle; `index.manifest.txt` has no store SHA-256, analysis config, k1/b or weights; `PARSER_VERSION` not bumped.
**Fix.** Enable versioning + 30-day noncurrent lifecycle on the artifacts bucket; upload the raw snapshot (or a compressed hash-addressed copy) to a durable bucket as part of the publish; extend `index.manifest.txt` with `store_sha256`, `analysis`, `k1`, `b`, `field_weights`, `parser_version`, `ontology_version`; test a restore drill.
**Effort.** 1–2 days plus a drill.

### 7. The documentation contradicts the artifacts in ways that will be found
**Why it matters.** This project's differentiator is honesty. The stale pages are the ones a skeptical reader opens first (`limitations.md`, `about.md`, the ADRs).
**Evidence.** §2.9 items 1–10: limitations superseded by CP19-v2/CP23/CP25; `about.md` still asks to "measure cross-collection transfer" and "publish the accessibility audit", both already done; ADR 015 self-contradictory; ADR 017 says CI never ran; `Cargo.toml:23` claims a SIMD module that does not exist; `docker/prometheus.yml` says `/metrics` is missing; compose defaults to `indexes/v1`; deploy runbook omits `VITE_API_BASE`; `summary.md` labels a plain-BM25 run "BM25F".
**Fix.** One "truth pass" regenerating `limitations.md` and `about.md` from the README, correcting the three ADRs and the Cargo comment, and strengthening the new claims check to compare each headline number to its source artifact rather than to another document. A `docs/claims.json` with `{claim, value, source_command}` would make drift impossible to miss.
**Effort.** 1–2 days, very high return.

### 8. API and product surface are demo-shaped
**Why it matters.** The expansion plan will hit these immediately.
**Evidence.** `MAX_K = 100` (`routes.rs:45`), no pagination/cursor; `MAX_MATCH_K = 200`; rate limit is a global bucket behind CloudFront; no API keys; OpenAPI/TS/Rust types are three hand-maintained copies; `CacheKey` is per-process; no ETag/`Cache-Control`.
**Fix.** Add cursor pagination and a stable `next` token; raise export limits; implement trusted-proxy rate limiting (CloudFront signed header) and per-key quotas when auth is added; generate the TS client and a schema-level contract test from OpenAPI; add `ETag` on search results and `Cache-Control` on trial detail; document a deprecation policy.
**Effort.** 1–2 weeks.

### 9. Supply chain and toolchain are pinned but not watched
**Why it matters.** A production service needs to know when a dependency is vulnerable or EOL, and to be able to rebuild images reproducibly.
**Evidence.** No Renovate/Dependabot; `node:18-alpine` in `docker/web.Dockerfile` (EOL 2025-04) while CI uses Node 22; `nginx:alpine` floating; no digest pinning; Python requirements unhashed; mypy unenforced at 78 errors; no terraform/docker/Trivy steps in CI.
**Fix.** Node 22 base; digest-pin all base images; add Renovate (or Dependabot) with grouped updates; `pip-compile --generate-hashes` or `uv lock`; either fix mypy to zero and enforce it or remove it from the plan; add `terraform fmt -check/validate` (and `plan` on PRs with a read-only role), `docker build`, and Trivy to CI.
**Effort.** 3–5 days.

### 10. Operational sharp edges that will bite at the worst time
**Why it matters.** Individually small; together they make incidents longer.
**Evidence.** SIGTERM not handled (`main.rs:140`); stream record mode 500× slower for search (Appendix A.1); `seen_terms` drops a field-scoped duplicate (`search.rs:1433`); `suggest` blocks a worker for ~0.6 s on first request; 500s echo internal paths; `suggest`/search have no admission control; body limit relies on axum's default.
**Fix.** Handle SIGTERM with `tokio::signal::unix`; make stream mode either offset-indexed for snippets or documented as detail-only and rejected for search; dedupe by `(term, fields, weight, required)`; preload the concept dictionary at startup; return generic 500 text plus a request id; set an explicit `DefaultBodyLimit`; add a bounded search pool.
**Effort.** 2–4 days as a batch.

---

## 5. What is genuinely impressive (and should be highlighted more)

These are not consolation prizes. They are the parts a senior reviewer will remember, and several are stronger than the headline claims.

1. **The segment format and reader.** An immutable on-disk format with CRC-32, a versioned manifest, per-block statistics, optional positions, and a reader that mmaps the file, validates layout *before* trusting counts, and `madvise`s away the pages it no longer needs. The corrupted-`term_count` bug (a 25.7 GB allocation caught by a bit-flip property test, then fixed with a structural bound) is a textbook example of tests finding a real, dangerous bug. This is the most credible "from scratch" claim in the repo.
2. **Exactness as a build gate.** Four retrieval strategies, one exhaustive reference, randomized corpora, 100,000 queries, identical doc ids/order/scores within 1e-6, and a deterministic tie-break. Most projects assert "WAND is exact" in a comment; this one tests it at scale (`pruning.rs:841-870`, `CP-TEST.md:113-125`).
3. **Deterministic artifacts.** Byte-identical index rebuilds and byte-identical ingest reruns are tested, not assumed, and manifests carry SHA-256 per file and for the input. For a data product, this is the foundation everything else stands on.
4. **Honest evaluation culture.** "Where TrialScope loses", the analysis ablation that admits Lucene still wins, the reranker CV that says nfcorpus has no gain, the transfer experiment that is negative both ways, the in-sample labels called out in the log, the open-loop load test that publishes the bad cache-cold numbers next to the good cached ones. This is rarer than the code quality and more valuable.
5. **The hot-swap design.** `RwLock<Arc<AppState>>` with per-request generation snapshots, a fresh cache per generation, a failed load that leaves the old index serving, and a 1,500-request zero-error drill across swap+rollback. This is real production machinery, not a diagram.
6. **Privacy that is tested.** Redacted `Debug`, no profile in the query cache (match uses the uncached path), no profile in logs, a test that writes a marker into every profile field and then scans the response, the debug output, the audit line and every file on disk. The user-facing content warning and the privacy page match the implementation.
7. **Dependency minimalism.** 75 crates for an HTTP server with compression, mmap and a reranker; std-only metrics, JSON logging, token-bucket limiter and open-loop load generator. `cargo deny` (permissive licenses only, no wildcards) and `cargo audit` in CI. For a portfolio project, this signals judgement.
8. **The record-store redesign.** Diagnosing 822 MB of RSS as raw record lines, replacing it with an unlinked sidecar + offset table, measuring 66% reduction and a sub-millisecond detail path, and keeping a streaming fallback — with before/after numbers. That is a complete performance-engineering loop.
9. **Accessibility and XSS in a small frontend.** Axe on every surface, keyboard tests for the modal and filters, focus restoration, `aria-controls` only when the panel exists, and a snippet renderer that provably cannot execute injected markup. Many production React apps do less.
10. **It actually runs.** I started the release server against the committed artifacts and reproduced the published stats (`9000` docs, `v2`, `209908` terms, `2` segments), the exact top hit and score for `breast cancer` (`NCT00002644`, `51.205738`), and the round-trip match endpoint. The demo is not a mock.

---

## 6. What would change the verdict fastest

If the goal is "production-grade", the shortest path is not more engine work. It is, in order:

1. Make the eligibility claim true end-to-end (deploy v2 rules, hand-label, gate).
2. Close the network/secrets holes (SG, TLS origin, metrics auth, SSM, MFA).
3. Make the gates real and derive the README numbers from artifacts.
4. Unify the serving and evaluated ranking paths, then measure the served endpoint.
5. Add the boring operational layer (log shipping, alarms, backups, SLO).

Items 1–3 are days, not weeks, and they change the story from "impressive prototype with overstated README" to "credible system with honest evidence". Items 4–5 are the actual engineering programme.

---

## Appendix A — independent checks performed

All commands were read-only with respect to the repository. The server was started from the existing release binary; it created only an unlinked temporary sidecar (default mode) and wrote logs under `/tmp`.

### A.1 Live server on the committed 9k artifacts

```
BROWS_PRIV_RECORD_MODE=stream ./target/release/browspriv-server \
  --index data/indexes/v2 --store data/parsed/v1 --rules data/eligibility/v1 \
  --addr 127.0.0.1:18099
```

- `GET /healthz` → `ok`
- `GET /api/v1/stats` → `{"documents":9000,"index_version":"v2","snapshot_date":"2026-12-06","terms":209908,"segments":2,...}`
- `GET /api/v1/search?q=breast cancer&k=3` → first hit `NCT00002644`, score `51.205738` (identical to the CP13 TREC export example)
- `POST /api/v1/match` with a 52-year-old female breast-cancer profile → grouped response, criteria explanations, `likely_ineligible` for the tamoxifen-prevention trial (5 violated, 9 unknown)
- Startup log: `loaded 9000 documents, 8984 rule sets, 2 segments, index version v2`; `BM25F field weights: brief_title=2,...,eligibility_text=1.5,...`; `reranker: 96 trees from data/models/reranker-v2.txt`

Latency, default indexed record mode, 10 distinct uncached queries over HTTP (`curl time_total`):

```
diabetes 0.001290  asthma 0.001092  heart attack 0.001348  hypertension 0.001531
melanoma 0.000954  leukemia 0.001009  kidney failure 0.001621  depression 0.001175
covid 0.001135  Alzheimer 0.001147        cached repeat: 0.000466
VmRSS: 106,588 kB
```

Stream record mode, same queries: `0.745 / 0.485 / 0.490 / 0.806 / 0.429 / 0.594 / 0.618 / 0.445 / 0.430 / 0.532` seconds. The O(n)-per-snippet decode dominates.

### A.2 Reproduced Lucene baseline

```
python3 scripts/eval_ndcg.py data/lucene/runs/nfcorpus-bm25.run.tsv data/lucene/converted/nfcorpus/qrels.trec
  -> nDCG@10 = 0.3218 (queries in qrels: 323, with run results: 308)
python3 scripts/eval_ndcg.py data/lucene/runs/scifact-bm25.run.tsv data/lucene/converted/scifact/qrels.trec
  -> nDCG@10 = 0.6789 (queries in qrels: 300, with run results: 300)
```

### A.3 Counts and artifacts

```
find crates -name '*.rs' -print0 | xargs -0 wc -l        -> 30,923 lines
find python -name '*.py' -print0 | xargs -0 wc -l        -> 10,683 lines
find web/src -name '*.ts*' | xargs wc -l                 ->  7,552 lines
grep -rn '#\[test\]' crates | wc -l                      ->    345
grep -rn '#\[tokio::test' crates | wc -l                 ->     38
grep -rn '#\[ignore' crates | wc -l                      ->      1
pytest --collect-only -q (11 files)                      ->    362 tests
find web/src -name '*.test.*' | wc -l                    ->     20 files, 139 it()/test()
du -sb data/indexes/v2                                   -> 21,161,780 B
bash scripts/disk_check.sh                               -> PASS 14.16 GB <= 15 GB
grep -c '^name = ' Cargo.lock                            ->     75 crates
python3 scripts/claims_check.py                          -> 30/30 traceable, exit 0
```

### A.4 Artifact inspection

Decoded one line of `data/eligibility/v1/rules.jsonl.zst`:

```
record keys: ['trial_nct', 'criteria']
criterion keys: ['id','polarity','kind','slots','confidence','span','text']
slots keys: ['conditions','drugs','lab','time_window','negated']   # no 'labs'
confidences in first record: [0.6, 1.0]
decompressed lines: 8984
```

`data/indexes/v2/index.manifest.txt` records counts, per-field lengths, segment paths/sizes/CRC and `positions=1`, but no analysis config, k1/b, field weights, parser version or input-store hash.

`fixtures/judged/` contains nfcorpus/scifact corpora, qrels, queries, `baseline.json`, `thresholds.json`, `harmful-change.patch`, `manifest.json` — **no `eligibility.json`**.

---

## Appendix B — evidence read

**Docs:** `README.md` (10:08 revision); `docs/ROADMAP.md`; `docs/benchmarks/summary.md`; `scripts/claims_check.py`; `docs/PRD.md` (sections 6–18, 22); `docs/PLAN.md`; `docs/checkpoints.md`; `docs/limitations.md` (10:17 revision); `docs/about.md` (10:17 revision); `docs/safety.md`; `docs/privacy.md`; `docs/budget.md`; `docs/formats.md`; `docs/CI.md`; all 18 ADRs (esp. 003, 007, 008, 012, 013, 015, 016, 017, 018); benchmark pages `ours-vs-lucene.md`, `lucene-baseline.md`, `loadtest.md`, `ci-fixture.md`; OpenAPI `docs/api/openapi.yaml`; runbooks `deploy.md`, `rebuild-index.md`, `rollback.md`, `rotate-secrets.md`, `refresh-snapshot.md`; logs `FINAL-VERIFICATION.md`, `CP-TEST.md`, `CP-TEST-PY-WEB.md`, `CP7.md`, `CP8.md`, `CP8b.md`, `CP12.md`, `CP13.md`, `CP14-16*.md`, `CP17.md`, `CP18.md`, `CP19-v2.md`, `CP20.md`, `CP21.md`, `CP23-registry-scale.md`, `CP25-a11y.md`, `CP3-refresh.md`.

**Code:** every Rust crate's `lib.rs` and manifests; `engine/{tokenizer,analysis,query,index,bm25,bm25f,pruning,concepts,rerank}.rs`; `indexer/{builder,segment,segment_reader,postings,codec,attributes}.rs`; `server/{routes,search,state,matching,rules,records,swap,rate_limit,metrics,logging,ranking,profile}.rs` and the integration tests; `eligibility/{criterion,matcher,explanation,profile}.rs`; `tools` binaries; `python/{ingest,eligibility_parser,labeling,ranker,eval,nlp}`; `web/src` (API client, router, snippet, tests); `infra/**/*.tf`; `docker/*`; `scripts/*`; `.github/workflows/ci.yml`; `.git/config` (read as a file, no git command).

---

## Appendix C — limits of this audit

- **No AWS access.** Deployment state, cost, IAM and the live staging version are unverified. CP12's account of the apply is the only evidence.
- **No network.** The GitHub Actions run, the Maven/Anserini download and the live CloudFront URL were not checked.
- **No full test run.** The audit was read-only; building or running `cargo test` writes to `target/`. Test-count claims are static counts plus the project's own logs (which disagree with each other in timestamp order, as noted).
- **No rebuild of `beir_eval`.** The "ours" nDCG numbers are corroborated from committed runs/logs, not independently reproduced; the Lucene side *was* reproduced.
- **Concurrent edits.** Another worker revised `README.md` (09:53 and 10:08), `docs/limitations.md` (10:05 and 10:17), `docs/about.md` (10:09 and 10:17), added `docs/ROADMAP.md`/`docs/benchmarks/summary.md`/`scripts/claims_check.py` (10:06-10:07) and `docs/research/EXPANSION-CATALOG.md` (10:03) during the audit. Hashes pin the reviewed state; two README findings were fixed mid-audit and the report says so.
- **Line numbers** refer to the snapshot above and will drift with edits; function names are given where it matters.
- **External facts** (Node 18 EOL, Anserini version) are general knowledge and labelled where used; no claim in the table depends on them.

---

## Appendix D — remediation, 2026-12-14

The repository is public, so everything below was published before this date.

**What was exposed.** `docs/budget.md` named the AWS account, the CLI principal, its
account-wide `AdministratorAccess` policy and an MFA status note; `docs/logs/CP1.md`
repeated the account and principal; runbooks, session logs and `infra/README.md` repeated
S3 bucket names that embed the account ID; `docs/research/AUDIT.md` (this file) quoted the
same details. No access keys, session tokens or secret values were ever committed — the
exposure was identity and posture, not credentials.

**Remediation.**

- All markdown occurrences of the account ID and principal name were replaced with
  `<ACCOUNT_ID>` / `<CLI_USER>`, and the identity section of `docs/budget.md` now states
  that identifiers belong in private notes only.
- `.gitignore` blocks `.terraform/`, `*.tfstate`, `*.tfstate.*` and `crash.log`.
- History was rewritten across all refs (branches and tags) in a clone, then force-pushed.
  A verification pass over every ref confirms zero commits containing the principal name
  or containing the account ID inside markdown.
- GitHub still serves the pre-rewrite commits by SHA until it runs garbage collection or
  support purges them. That purge request is the remaining action; a backup bundle of the
  pre-rewrite repository is kept outside the working tree.

**Correcting this audit.** Item 4 and the secrets row above claimed the CLI user had no
MFA. That was wrong: `iam list-mfa-devices` on 2026-12-14 shows a U2F device
(`bitwarden-…`) enabled 2026-12-06. What was missing is *enforcement* — a long-lived access
key does not need the device. On 2026-12-14 the managed policy
`RequireMFAForSensitiveActions` was attached to the principal, denying `iam:*`,
`organizations:*`, `ce:*` and `budgets:*` when the session is not MFA-authenticated. Deploy
permissions (S3, CloudFront, SSM) were re-tested afterwards and still work.

**Accepted residual.** The account ID remains literal in tracked IaC — `name_prefix`,
the Terraform backend bucket and `scripts/deploy_instance_setup.sh` — because those
strings name live S3 buckets, instances and alarms. Account IDs are not secrets; the
buckets are private and reached only through CloudFront OAC. Removing the literal means
renaming live resources, which is a separate migration, not a text edit. Revisit it when
infra is next touched.

**Rule for future edits.** Do not record account IDs, principal names, MFA device ARNs,
key IDs, recovery codes or state bucket names in tracked files. Use placeholders; keep the
real values in private operations notes outside the repository.
