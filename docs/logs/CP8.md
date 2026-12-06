# CP8 log - BM25F field weighting and filter integration

Status: BM25F scoring is implemented in the engine and wired into the BEIR
harness; attribute-filter integration is implemented in the server search path
and measured pre- vs post-filtering on the trial index. This log records the
ranking and filter tables for the M2 milestone.

## Delivered

- `crates/engine/src/index.rs`: `InMemoryIndex::add_document_fields(doc_id,
  &[(field, text)])` stores per-field postings, per-field document lengths and
  per-field token totals, and still maintains the combined postings (fields
  concatenated, global positions) so plain BM25 keeps working on the same
  index. Field accessors: `field_postings`, `field_length`,
  `average_field_length`, `field_doc_count`.
- `crates/engine/src/bm25f.rs`: `Bm25f::new(&index, params, field_weights)`
  with `params`, `field_weights`, `idf`, `score_term` and `search`. The
  existing `Bm25` is untouched.
- `crates/tools/src/bin/beir_eval.rs`: `--bm25f`, `--title-weight`,
  `--body-weight`. The title (field 0) and text (field 1) are indexed as two
  fields; run lines are tagged `bm25f`.
- `crates/server/src/search.rs`: `AttributeFilter` (`status_mask`,
  `phase_mask`, `age_days`), `FilterMode::{Pre, Post}`, `POST_FILTER_POOL`, and
  `rank` / `rank_with_pool` sharing the search scoring path. `search()` itself
  is unchanged for callers.
- `crates/server/src/bin/filter_bench.rs`: the pre/post measurement harness
  (`cargo run --release -p browspriv-server --bin filter_bench`).

## BM25F formula and decisions

```
score(D, t) = sum over fields f of
    w_f * idf(t) * tf(t, f, D) * (k1 + 1)
        / (tf(t, f, D) + k1 * (1 - b + b * |D_f| / avgdl_f))
```

- Each field saturates independently and the weighted saturated scores are
  summed (the brief's BM25F variant), rather than saturating a weighted term
  frequency once.
- IDF is computed once per term over the whole collection (a document counts
  once even when the term occurs in several fields). Field-local IDF would
  make a term's rarity depend on where it occurs.
- Weights are indexed by field id; a field with no weight (or weight 0) scores
  nothing. `InMemoryIndex::add_document_fields` keeps field-local positions in
  the field postings and concatenation positions in the combined postings.
- Filter integration: `FilterMode::Pre` applies the attribute filter after
  posting collection and before score accumulation, so filtered documents are
  never scored. `FilterMode::Post` scores everything, keeps the top
  `POST_FILTER_POOL = 1000`, then filters. The IDF is always computed from the
  unfiltered document frequency, so both modes rank with the same scoring
  function and only the filter placement differs. This was a measured bug in
  the first implementation: filtering while collecting frequencies changed
  IDF and made the two modes rank differently.

## BEIR tuning: BM25 vs BM25F

Protocol: 5-fold topic-level cross-validation over the judged topics of the
BEIR test qrels (323 nfcorpus, 300 scifact), Porter analysis, hits = 1000.
Folds are assigned round-robin over qid-sorted topics. For every fold the
config is selected on the four training folds only and scored once on the
held-out fold; the reported mean is the mean of the five held-out scores.
Grid: BM25 over k1 in {0.9, 1.2} x b in {0.4, 0.75}; BM25F over title weight
in {0.5, 1, 2, 3} x the same k1/b grid, body weight fixed at 1.0. The tuning
driver was a temporary script under `/tmp` (it is not committed; `scripts/` is
owned elsewhere), and it imports the repo's pure-stdlib metrics from
`python/eval`.

Held-out nDCG@10 per fold:

| Collection | Model | fold 0 | fold 1 | fold 2 | fold 3 | fold 4 | mean ± sd |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | BM25 | 0.2283 | 0.3294 | 0.3517 | 0.3418 | 0.3046 | 0.3112 ± 0.0495 |
| nfcorpus | BM25F | 0.2375 | 0.3253 | 0.3625 | 0.3433 | 0.3055 | 0.3148 ± 0.0481 |
| scifact | BM25 | 0.6490 | 0.6248 | 0.7171 | 0.7157 | 0.6530 | 0.6719 ± 0.0420 |
| scifact | BM25F | 0.6495 | 0.6162 | 0.7245 | 0.7155 | 0.6353 | 0.6682 ± 0.0489 |

Configs selected per fold:

| Collection | Model | fold 0 | fold 1 | fold 2 | fold 3 | fold 4 |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | BM25 | k1=1.2 b=0.4 | k1=1.2 b=0.4 | k1=1.2 b=0.4 | k1=1.2 b=0.4 | k1=1.2 b=0.4 |
| nfcorpus | BM25F | w=0.5 k1=1.2 b=0.75 | w=0.5 k1=1.2 b=0.75 | w=0.5 k1=1.2 b=0.75 | w=0.5 k1=1.2 b=0.4 | w=0.5 k1=1.2 b=0.75 |
| scifact | BM25 | k1=1.2 b=0.75 | k1=1.2 b=0.75 | k1=1.2 b=0.4 | k1=1.2 b=0.75 | k1=1.2 b=0.75 |
| scifact | BM25F | w=0.5 k1=0.9 b=0.75 | w=0.5 k1=1.2 b=0.75 | w=0.5 k1=0.9 b=0.4 | w=0.5 k1=0.9 b=0.4 | w=0.5 k1=0.9 b=0.4 |

Title weight is selected as 0.5 in all ten folds. Mean nDCG@10 over the k1/b
grid, per title weight (descriptive, all judged topics):

| Collection | w=0.5 | w=1 | w=2 | w=3 | BM25 mean (best) |
| --- | --- | --- | --- | --- | --- |
| nfcorpus | **0.3155** | 0.3136 | 0.3088 | 0.3026 | 0.3084 (0.3111) |
| scifact | **0.6731** | 0.6628 | 0.6350 | 0.6135 | 0.6719 (0.6741) |

The trend is monotone in both collections, so 0.5 sits at the grid edge; an
exploratory run at w=0.25 (not part of the CV protocol) scores 0.3139 on
nfcorpus and 0.6638 on scifact, both worse than w=0.5.

Full-data winners (selected on all topics, so these are optimistic; the CV
means above are the honest estimates):

| Collection | Model | Config | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- | --- |
| nfcorpus | BM25 | k1=1.2 b=0.4 | 0.3111 | 0.5164 | 0.2345 |
| nfcorpus | BM25F | w=0.5 k1=1.2 b=0.75 | **0.3163** | **0.5208** | **0.2346** |
| scifact | BM25 | k1=1.2 b=0.75 | 0.6741 | 0.6386 | **0.8992** |
| scifact | BM25F | w=0.5 k1=0.9 b=0.4 | **0.6749** | **0.6427** | 0.8976 |

Reading: BM25F at the tuned title weight beats tuned BM25 on nfcorpus
(+0.0036 CV mean, +0.0052 full-data) and is a wash on scifact (-0.0037 CV
mean, +0.0008 full-data). Per-fold standard deviations are ~0.05, an order of
magnitude larger than the differences, so on these two 2-field collections the
honest claim is "no reliable BEIR gain, but title weight 0.5 is consistently
preferred". The 8-field trial index is a different field mix; the weights
there need tuning on trial judgments, not transfer from BEIR.

## Filter integration on the trial index

Setup: `data/indexes/v2` (9000 trials), filter = status in
{RECRUITING, ENROLLING_BY_INVITATION} AND phase has 2 or 3 AND a 40-year-old
patient is inside the age window. 177 of 9000 trials match (2.0%). Queries:
`cancer`, `diabetes`, `breast cancer`, `asthma`. 200 timed runs per query and
mode after 10 warmup runs, k = 10, release build, WSL2 Ubuntu.

| Query | pre p50 | pre p95 | post p50 | post p95 | p50 speedup |
| --- | --- | --- | --- | --- | --- |
| cancer | **0.745** | **1.209** | 1.288 | 2.046 | 1.7x |
| diabetes | **0.361** | **0.451** | 0.761 | 1.299 | 2.1x |
| breast cancer | **1.020** | **1.589** | 1.735 | 2.963 | 1.7x |
| asthma | **0.100** | **0.164** | 0.199 | 0.254 | 2.0x |

Top-10 agreement at the default pool (1000): identical for all four queries
(10/10 common). The deepest pre-filter top-10 document sits at unfiltered rank
420 (cancer), 649 (diabetes), 232 (breast cancer) and 354 (asthma), i.e. all
within the pool, which is why they agree. Recall as the pool shrinks
(common/returned of 10):

| Query | pool=50 | pool=100 | pool=250 | pool=1000 |
| --- | --- | --- | --- | --- |
| cancer | 1/1 | 1/1 | 5/5 | 10/10 |
| diabetes | 0/0 | 0/0 | 2/2 | 10/10 |
| breast cancer | 1/1 | 2/2 | 10/10 | 10/10 |
| asthma | 1/1 | 1/1 | 5/5 | 10/10 |

Post-filtering returns fewer than 10 results once fewer than 10 matching
documents fall inside the pool; it never returns a wrong document, it loses
recall. The pool needed for full agreement is the unfiltered rank of the
tenth matching document, which is 232-649 here.

Selectivity check (query `cancer`, same two modes, different filters):

| Profile | matching | pre p50 | pre p95 | post p50 | post p95 |
| --- | --- | --- | --- | --- | --- |
| strict (status + phase + age) | 177 | **0.706** | **1.053** | 1.281 | 1.935 |
| status only | 963 | **0.731** | **1.179** | 1.279 | 2.142 |
| everything matches | 9000 | 1.301 | 2.234 | **1.264** | **2.032** |

Pre-filtering pays a filter check per posting, so it is only a win while the
filter actually skips work; at 100% selectivity it is ~3% slower. At 2%
selectivity it is 1.7-2.1x faster at p50.

## Recommendation

- **Default to pre-filtering for attribute filters.** On the measured filter
  it is 1.7-2.1x faster at p50 and 1.6-2.9x at p95, and it cannot lose recall.
  Keep post-filtering as a fallback when a filter is expected to match almost
  everything (the crossover measured here is near 100% selectivity), and keep
  the pool parameter for callers that must cap the sort.
- **BM25F is the ranking default for the trial index, with weights to be
  tuned on trial judgments.** On BEIR the tuned title weight is 0.5 (body 1.0)
  and the gain over tuned BM25 is within fold noise; the machinery, not the
  BEIR transfer, is the deliverable. A starting trial configuration is title
  0.5, summary/description/eligibility 1.0, conditions/interventions 1.0, mesh
  1.0, then coordinate ascent on judged trial topics.

## Verification

```sh
cargo fmt --all --check
cargo clippy -p browspriv-engine -p browspriv-tools -p browspriv-server -- -D warnings
cargo test -p browspriv-engine -p browspriv-tools -p browspriv-server
cargo run --release -p browspriv-server --bin filter_bench
```

Result: fmt clean; clippy clean with `-D warnings`; 74 engine, 48 server and 5
tools tests pass, 0 failures; the BEIR harness reproduces the published
nfcorpus Porter baseline exactly (0.3091 nDCG@10 at k1=0.9 b=0.4), which
validates the run pipeline before the tuning runs.

## Notes and follow-ups

- `Bm25f` has no phrase scoring yet; phrase clauses on the on-disk index are
  still scored by the server's exact-position path.
- The trial-index search still scores "BM25F-lite" (one field set, weight 1.0
  per field) in `search.rs`; wiring the engine's `Bm25f` into the server
  scoring path over the 8 field namespaces is the next step, and the filter
  measurements here are independent of that weighting.
- The CV driver is a temp script; if the team wants reproducible tuning, it
  belongs in `scripts/` (owned elsewhere) with the run files.
