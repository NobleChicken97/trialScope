# Long-query latency at 615k: diagnosis and options

**Status:** research note, 2026-12-13. Read-only: no code changed, no benchmark re-run. Measured numbers are
cited; derived ones are labelled **estimate**. **Question:** why do long natural-language queries miss the 40 ms
p95 **stretch** target (95.1-120.2 ms) when short queries meet 40 ms (14.6-24.0 ms), and what can be done without
giving up relevance? The long class already meets its adopted interim budget of 150 ms
([latency-targets](../benchmarks/latency-targets.md)); this note is about the stretch, not a release blocker.
**Base:** [CP-SERVING](../logs/CP-SERVING.md) stages 0-4 (the only serving measurements at 615k),
[CP-SCALE](../logs/CP-SCALE.md), [benchmarks summary](../benchmarks/summary.md), and the code cited below. The
measured index: 615,622 documents, 25 segments, 8,548,065 terms, 194,773,001 postings, 1,151.1 MiB, 2.02 GiB idle.

## 0. Decision-ready summary
The 40 ms **stretch** target misses on one class only. Long queries score 91k-236k documents at ~1.7 us each;
short queries score 5.5k-98k. Nothing else is large: plan 4.0-6.5 ms, snippet 4.7-21.2 ms, decode ~1/8 of wall.

| Option | Mechanism | Long p95 | Judged quality | Exact top-k | Effort |
|---|---|---|---|---|---|
| **A. Planner df/IDF floor** | drop terms above a document-frequency fraction | 324 -> **122.5 ms measured** (sequential); **~45-60 ms estimate** at 8 workers | **-3.8% scifact, -4.9% nfcorpus** at 0.05 (measured, wrong domain) | yes, for the reduced query | S to ship, L to justify |
| **B. Funnel: prune, then rescore** | top-N with the rarest terms, rescore N with all terms | **~45-70 ms estimate** | unmeasured; risk is candidate recall, and it is measurable | **no** | M-L |
| **C. Exact engineering** | balanced doc-range shards, two-phase seed, flatter cursor | **~50-85 ms estimate** (from 95-120) | none by construction | yes | M |
| **D. Capacity** | 8-16 physical cores plus admission control | **~55-70 ms (8C), ~35-55 ms (16C) estimate** | none | yes | S infra, M pool |

**Bottom line:** 40 ms p95 for the long class is **not reachable on this machine with this index and no quality
loss**. The score stage alone is ~400 ms of CPU per long query at the measured per-document cost, and 4 physical
cores turn that into ~120 ms before any serial stage. The realistic exact-path floor is ~50-85 ms. Hitting 40 ms
needs at least two of: a ~2x per-document cut, ~2x more physical cores, or a term-dropping policy measured at
3.8-4.9% nDCG. The priced full-registry shapes (`t3.medium`/`t3.large`) are **2 vCPU**, so they would be slower
than the 8 vCPU box these numbers come from; an ≥8 vCPU instance is unpriced ([FULL-REGISTRY-COST](FULL-REGISTRY-COST.md)).

## 1. Diagnosis
### 1.1 The exact path
1. `rank_candidates` ([`crates/server/src/search.rs:982`](../../crates/server/src/search.rs)) calls
   `plan_query_terms` (`:1295`), which runs `planning::plan_terms`
   (`crates/engine/src/planning.rs:118`) on posting volume from `term_posting_volume` (`search.rs:1328`):
   8 fields x 25 segments dictionary lookups per term, no decode, no cache. `expand_term_planned` (`:1341`) then
   builds one cursor per survivor over 8 field lists (`:1098`).
2. `retrieve_parallel` (`crates/engine/src/bm25f_retriever.rs:656`) gives whole segments to up to
   `min(available_parallelism, 25)` scoped threads, each running `retrieve` (`:357`) on a `SegmentIndex::scoped`
   view: required and excluded sets, cursors, the Block-Max WAND loop (`:502-579`), top-k merge.
3. Per scored document, `SegmentTermCursor::contribution` (`crates/engine/src/segment_index.rs:905`) takes the
   8-field minimum (`doc_id`, `:862`) and, per field present, does `at()`, `length()` and one
   `scoring::contribution`; `advance` (`:873`) takes the minimum again. That is the ~1.6-1.7 us/document.

### 1.2 Why the pivot degenerates
`pivot_block_max` (`bm25f_retriever.rs:781`) sums the block bounds of the cursors present at the first document.
If that sum already reaches the k-th score, the pivot is that document, `skip_block` (`:876`) does not fire, and
the next document is scored. CP-SERVING section 8.3 measured exactly this: at **every** pivot the combined bound
was at or above the threshold, and 63-64% of scored documents had a bound margin of 20+ points (average ~40).

So for the long class WAND is not pruning to a top-k; it is a document-at-a-time scan of the **union of the query
terms' postings** with full BM25F per document. That is why cost tracks posting volume (235k documents, ~38% of
the corpus, on the p95 query) and why tighter bounds cannot help: the bound sums 9-13 terms of which a document
contains a few, while the k=10 threshold sits far below it.

### 1.3 Measured stage budget
Stage 4, rounds 6a-6c, 615k, k=10, planner on, 8 workers (CP-SERVING 9.4):

| Stage | Short class | Long p95 query | Note |
|---|---:|---:|---|
| plan | ~2-4 ms | 6.4-6.5 ms | 200 dictionary lookups per term, no cache |
| score (wall) | ~2-14 ms (derived) | 79.5-90.2 ms | 91k-236k docs scored, ~1.7 us each |
| decode (wall share) | small | ~1/8 of score | 45-158 ms CPU summed over workers |
| snippet | 4.5-6 ms | 4.7-21.2 ms | record page reads for <=10 results |
| **total** | **11.2-24.0** | **94.4-119.5** | client time agrees within 1 ms |

Sequential control (stage 3, same index): 324.4 ms p95, 196,023 docs on the same query. Parallelism is the whole
3.2-3.4x gain; the seed alone is 1.2-1.5x.

### 1.4 What is ruled out, and verification notes
Decode is 28-48 ms sequential and ~1/8 of parallel wall, so codec work cannot close the gap; the true Block-Max
pivot left `docs_scored` unchanged (81,553 / 196,023 / 61,264 in every stage-3 round); 16-posting and suffix-max
bounds cut scored documents 8-25% and made wall time **worse**, both reverted. Four notes on the numbers in
circulation:

- **615,411 vs 615,622.** The registry snapshot was 615,411; the latency index was rebuilt on 2026-12-10 with
  **615,622** documents (`data/indexes/full/index.manifest.txt`). Latency belongs to 615,622.
- **61k-196k docs scored** is the **stage-3 sequential** range; parallel retrieval scores **91k-236k** (the first
  `workers` segments start unseeded).
- **28-54 ms decode** is the stage-2 sequential accounting; stage 4 reports summed CPU (45-158 ms), wall share ~1/8.
- **Percentiles are n=3.** "Long p95" is the worst of three queries per round over three rounds
  (95.1 / 100.1 / 120.2), not a query population, and the texts are not in the repo (they lived in a `/tmp`
  script), so the measurement is not reproducible from a clean checkout.

## 2. Options
### A. Planner document-frequency floor, judged before shipping
**Mechanism.** `plan_terms` drops a term whose mean per-field posting volume exceeds `max_df_fraction` x N
(`planning.rs:36`, default **0.5**). At 0.5 the cap is **inert**: the largest mean per-field fraction in the top
25 terms is 0.479 (`of`), so today the planner is only a stopword filter. Lowering it targets exactly the terms
CP-SERVING section 2 named as left over (`patients`, `study`, `treatment`, `type`, `2`, ...) before any cursor is
built.
**Latency.** At 0.05 (round 3h, sequential): long class 53.1 / 122.5 / 98.4 ms, p95 **122.5** vs 324.4 at stage
3, postings 10.3M -> 3.2M. Applying the measured 3.2-3.4x speedup to the ~104 ms score share and adding the
12-29 ms serial stages gives **~45-60 ms p95 (estimate)**; CPU only, no memory change.
**Quality.** 0.05 measured **-4.9% relative nDCG@10 on nfcorpus** (0.3091 -> 0.2940) and **-3.8% on scifact**
(0.6712 -> 0.6456), both past the 2% gate in [checkpoints](../checkpoints.md). Caveat: biomedical *paper* corpora
at fixture parameters (k1=0.9, b=0.4), not trial studies at k1=1.2, b=0.75, so the transfer is an assumption. A
cap of 0.1-0.3 and a **guarded** floor (keep the 6 highest-IDF terms) are unmeasured and are the middle ground.
**Cost/effort/risk.** One constant plus an evaluation is S; the judged evidence is L because no long-query judged
set exists. Risk is relevance loss on exactly the broad queries users type. **Verify:** TREC Clinical Trials 2021
(75 judged topics over 375k trial documents, benchmarked in [trec-collections](../benchmarks/trec-collections.md);
data must be re-fetched) plus the BEIR pair against the 2% gate, and a long-query judged set before shipping any
value below 0.3.

### B. Funnel: prune the candidate pass, rescore with the full query
**Mechanism.** Stage 1 runs exact WAND with only the rarest m terms (m=4-6, or all terms below a df cut). Fewer
terms raise the k-th score, so the bound sum falls below it and the pivot prunes again. Stage 2 rescores the top N
(e.g. 1,000) candidates with **all** terms: ~12k contributions, ~2 ms.
**Latency.** **~45-70 ms p95 (estimate, high uncertainty).** The gain tracks how much of the posting union the
pruned terms cover; nothing is measured. Unlike A, the full score decides the order, so the damage is recall.
**Quality.** Unmeasured; it is a *recall@N* question the existing `beir_eval` harness can answer directly. Risk is
real for queries whose intent sits in a common term. **Not exact**: the result is not the true top-k of the full
query, so it needs its own contract and cannot reuse `pruned_top_k_matches_exhaustive_ranking_*` as proof.
**Cost/effort/risk.** M-L: a new retrieval mode, a recall evaluation, a documented non-exactness. Do not ship it
without a judged long-query set.

### C. Exact engineering: balance shards, seed earlier, flatten the cursor
All three preserve exactness and reuse the existing differentials.
**C1. Balance the work.** Segments hold 25,291 documents each (24 of them) and 8,663 in the last
(`data/indexes/full/segments/*/manifest.txt`). 25 tasks over 8 workers leaves one with 4 segments: makespan
4 x 25.3k = 101k documents against a 76.9k ideal, i.e. **1.31x**. A `SegmentIndex` view scoped by document range
rather than `Range<usize>` of segments (`segment_index.rs:161`) gives 8 x 6 equal shards. **~20-25% wall reduction
(estimate).**
**C2. Seed before, not during.** The first 8 segments start unseeded, which is why parallel `docs_scored` (235k)
exceeds sequential (196k). A cheap phase 1 (one small segment, or one per worker) publishes a valid threshold
first, recovering the measured 1.2-1.5x gain on every segment. More workers means less seeding, so 25 workers is
not automatically better.
**C3. Flatten the cursor.** Transpose each term's block to doc-major at load (one tf row per document), cache the
current contribution, drop the two extra 8-field `doc_id()` passes per visit. The 9.5 estimate is **~2x** on the
~1.7 us/document.
**Combined (estimate).** C2 and C3 cut the ~400 ms score CPU by 1.8-2.4x to ~170-220 ms; at 3.2-3.4x that is
~50-69 ms of wall, and C1's balance takes ~1.2-1.31x off the makespan -> **~38-57 ms of score plus 12-29 ms of
serial stages, i.e. ~50-85 ms total**. C1 cannot go below the CPU-bound wall, so this path does not reach 40 ms
without a further CPU cut. Zero quality change, small per-cursor memory, no format change, no new dependency.
**Verify:** `cargo test --release -p browspriv-engine -- --ignored` (100k differential), `segment_parity` (2k
queries), `pruned_top_k_matches_exhaustive_ranking_with_and_without_filters` (200 cases), then the 615k protocol:
`docs_scored` must fall and the top-10 stay bit-identical.

### D. Capacity: more physical cores plus admission control
**Mechanism.** The score stage is the parallel part. The box is an i5-10300H, **4 physical cores / 8 threads**
(benchmarks summary); 8 threads give 3.2-3.4x. 8 physical cores buy roughly another 2x on the score wall, 16 cores
roughly 3.5x, but the serial stages (plan 6.5 ms, snippet 4.7-21.2 ms) do not shrink.
**Latency.** **~55-70 ms at 8C, ~35-55 ms at 16C (estimate)**, zero quality change. Memory does not improve:
2.02 GiB idle stands, and a full-registry eligibility build adds an estimated ~4 GB (CP-SCALE 3), so 16 GiB is
the realistic shape. The deploy is now priced for memory ([FULL-REGISTRY-COST](FULL-REGISTRY-COST.md)):
`t3.medium` (4 GiB) $34.30/mo and `t3.large` (8 GiB) $67.01/mo with 20 GB gp3 on 2026-12-13 prices. Both are
**2 vCPU**, so neither has the cores this option needs; a compute-optimised >=8 vCPU, >=8 GiB instance is
**unpriced** in the repo.
**Risk.** Each request spawns up to `available_parallelism` scoped threads and the protocol is sequential; under
concurrent load this oversubscribes (CP-SERVING 9.5), so more cores can improve the single-query number and
worsen the loaded tail. **Verify:** the 615k protocol at 8C/16C plus a concurrent-load run at the target arrival
rate.

## 3. Recommended experiment order
Smallest first; each step has a stop condition. Steps 1-2 are config and measurement only.
1. **Commit a benchmark set and harness.** 20-50 public long and short queries, a script that runs the CP-SERVING
   protocol (fresh server, warmup, empty cache, k=10, no reranker) and emits p50/p95/stage lines. *Stop:*
   reproduce 95-120 ms long / 11-24 ms short within noise; if not, fix this first.
2. **Workers and serial-fraction sweep** with the existing binary: `BROWS_PRIV_SEGMENT_WORKERS` in
   {1, 2, 4, 8, 16, 25}, seed on/off. *Stop:* if `score` at the best setting is already <= 40 ms minus the
   measured serial stages, scheduling alone meets the gate; otherwise only C (and possibly D) can.
3. **C1 + C2.** *Stop:* <10% wall gain, or any top-10 difference.
4. **C3.** *Stop:* <15% score-stage gain, or any differential mismatch.
5. **Judged re-check of A** (TREC CT 2021 + BEIR + a long-query set), including a guarded floor and 0.1/0.2/0.3.
   *Stop:* >2% relative nDCG loss at every value that moves latency.
6. **B only if 5 fails and 40 ms is mandatory.** *Stop:* recall@1000 of the pruned pass below the judged top-10
   ceiling.
7. **D as a product decision,** with the load test in the same run.

## 4. Not worth doing
- **Tighter per-block bounds** (16-posting windows, suffix max). Measured: fewer documents scored, slower wall
  time; reverted (9.2).
- **A "true" Block-Max WAND pivot.** Measured: `docs_scored` identical because the bound already exceeds the
  threshold at every pivot (8.3). Keep the exact code, do not bill it as a latency lever.
- **Codec, plan caching, or snippet micro-work.** Decode is 28-48 ms sequential (~1/8 of parallel wall) and plan is
  4.0-6.5 ms (<7%); a 2x win on either saves <10 ms of ~100 and adds an index-version cache surface.
- **Assuming more workers is faster.** 25 coarse tasks; oversubscription buys little and costs seeding. Measure
  the sweep (step 2) instead of assuming 16 or 25 wins, and do not add a work-stealing runtime for this.
- **A larger postings block (256/512).** Looser bounds mean more documents scored, and it breaks format v3 for no
  measured gain.
- **MaxScore or a term-at-a-time rewrite.** Same bound family; no measured reason to expect a different
  `docs_scored`.
- **Relying on the CI latency gate.** It times `beir_eval` on nfcorpus+scifact on a shared runner with a 3x
  allowance ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml), "not a benchmark"); it cannot catch a
  615k serving regression.
- **Lowering k, or caching long queries.** k=10 is the product; long queries are unique, so the 256-entry cache
  helps repeats only.

## 5. Open questions and the data that would answer them
1. **No judged long-query set.** Nothing measures a term-dropping policy on the actual class. Need 50-100 long
   queries with graded judgments (TREC CT 2021 topics are short; `data/judged/trec` is empty and must be fetched).
2. **The benchmark is n=3 and uncommitted.** Need a committed query set and harness (step 1); until then every
   "p95" is the max of three queries.
3. **The tail query's term/df composition is unrecorded** (privacy). A text-free per-request df histogram would
   show which terms force the scan.
4. **The parallel ceiling is unmeasured.** No workers sweep, no per-segment makespan counter, no 4-worker control.
5. **Concurrency is untested at 615k.** All numbers are sequential.
6. **The latency-relevant instance is unpriced.** Memory-viable shapes are priced (2 vCPU, $34-67/mo), but none
   has the cores the latency target needs. Need one named >=8 vCPU, >=8 GiB instance and its monthly cost, plus a
   2-vCPU measurement to confirm the estimated regression on the deploy actually priced.
7. **The policy question is now evidence, not wording.** Per-class targets are adopted: short 40 ms met, long
   150 ms interim met, long 40 ms stretch not met. What would justify funding the stretch is the court's list:
   query-shape share, abandonment evidence, and a latency-capable priced instance. The first two do not exist and
   the third is priced only at 2 vCPU.
8. **`docs_scored` under the 0.05 cap is not recorded**, only latency and postings. One stage-timed run would make
   the A estimate defensible.

## 6. What would change the 40 ms target
The arithmetic is the constraint. The p95 long query scores 235k documents at ~1.7 us = **~400 ms of scoring
CPU**. On 4 physical cores the measured 3.2-3.4x speedup turns that into ~120 ms, and the measured 95-120 ms
totals are already at that floor. Serial stages (plan 6.4 + snippet up to 21 + HTTP) consume **12-29 ms** of any
40 ms budget, leaving 11-28 ms for scoring, i.e. 36-92 ms of CPU at 3.3x: **21k-54k documents**, or ~4-11x less
work than today.
- **Exact levers alone (C):** C2 + C3 at 1.8-2.4x -> ~50-69 ms of score wall, C1's 1.2-1.31x -> ~38-57 ms, plus
  12-29 ms serial = **~50-85 ms**.
- **Quality trade alone (A at 0.05):** 2.65x less score CPU -> **~45-60 ms**, at 3.8-4.9% nDCG on the only judged
  data available.
- **Capacity (D):** 16 physical cores at ~3.5x the current parallel throughput gives ~35-55 ms, no quality change,
  a materially larger bill.
- **The deploy actually priced:** `t3.medium`/`t3.large` are 2 vCPU, so scaling the score stage from 8 vCPU puts
  long p95 at **~250-400 ms (estimate)** — likely missing even the 150 ms interim budget. Measure one 2-vCPU run
  before deploying the full registry; it is a correctness check on the deploy decision, not a latency study.
- **A + C, or C + 16 cores,** plausibly reaches 40 ms. Either is a two-lever project, not a tuning pass.

**Honest version:** for this index on this machine, 40 ms p95 for long natural-language queries is not achievable
with one change and no quality tradeoff. The exact path lands at ~50-85 ms once all three engineering estimates
hold (central case ~65-75 ms); a quality trade of roughly 4% nDCG or roughly 2x more physical cores is what
closes the rest. Under the adopted per-class policy this is a **documented stretch debt, not a broken promise**:
the 150 ms interim budget is met and should be defended as a regression gate. Funding the stretch needs the
court's evidence (long-query share, abandonment, a latency-capable priced instance), not another tuning pass; if
it is funded, the order is C first, then A and D together — never A alone.

## Sources
- [CP-SERVING](../logs/CP-SERVING.md): stage timings, planner, Block-Max WAND, segment-parallel retrieval, every
  latency number here. [CP-SCALE](../logs/CP-SCALE.md): memory, index size, segments, 1 GB verdict.
- [latency-targets](../benchmarks/latency-targets.md): the adopted per-class policy this note sits under.
  [benchmarks summary](../benchmarks/summary.md): authoritative measured table.
- [SERVING-ARCHITECTURE](SERVING-ARCHITECTURE.md): the shipped design and its falsifiers.
  [FULL-REGISTRY-COST](FULL-REGISTRY-COST.md): the priced deploy and its vCPU shape.
- [ROADMAP](../ROADMAP.md), [PRD](../PRD.md), [checkpoints](../checkpoints.md): the gate, its scope, the floor.
