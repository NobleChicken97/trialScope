# ADR 010: Filter integration strategy

- Status: Accepted (CP8)
- Related: PRD v1.1 section 7.4, `docs/logs/CP8.md`,
  `crates/server/src/search.rs`, `crates/server/src/bin/filter_bench.rs`,
  `docs/formats.md` section 3, ADR 007

## Context

PRD 7.4 requires structured filters (age, sex, recruiting status, phase) to be applied
before or during top-k, chosen by measurement, with the tradeoff between pre-filtering
and post-filtering recall documented. The index keeps attributes in columnar arrays by
doc ID (ADR 007), so a filter is cheap per document - but how cheap relative to scoring
is exactly what decides where it belongs.

## Decision

- **Default to pre-filtering for attribute filters.** In `FilterMode::Pre` the filter
  runs after posting collection and before score accumulation, so filtered documents
  are never scored.
- **Post-filtering remains a fallback** for filters expected to match almost
  everything, with `POST_FILTER_POOL = 1000`: score everything, keep the top pool, then
  filter. The pool size is a caller-visible parameter for callers that must cap the
  sort.
- **IDF is always computed from the unfiltered document frequency**, so both modes rank
  with the same scoring function and only filter placement differs. This was a measured
  bug in the first implementation: filtering during frequency collection changed IDF
  and made the two modes rank differently.

## Measured

9,000-trial index; filter = status in {RECRUITING, ENROLLING_BY_INVITATION} AND phase
has 2 or 3 AND a 40-year-old is inside the age window (177 of 9,000 trials = 2.0%);
queries `cancer`, `diabetes`, `breast cancer`, `asthma`; 200 timed runs after 10 warmup
runs, k=10, release build, WSL2:

| Query | Pre p50 | Pre p95 | Post p50 | Post p95 | p50 speedup |
|---|---:|---:|---:|---:|---:|
| cancer | **0.745** | **1.209** | 1.288 | 2.046 | 1.7x |
| diabetes | **0.361** | **0.451** | 0.761 | 1.299 | 2.1x |
| breast cancer | **1.020** | **1.589** | 1.735 | 2.963 | 1.7x |
| asthma | **0.100** | **0.164** | 0.199 | 0.254 | 2.0x |

Top-10 agreement at the default pool was identical for all four queries (10/10). The
deepest pre-filter top-10 document sat at unfiltered rank 420, 649, 232 and 354 - all
inside the pool, which is why they agree. As the pool shrinks, post-filtering loses
recall (e.g. `cancer`: 1/1 at pool 50, 5/5 at 250, 10/10 at 1000): it never returns a
wrong document, it returns fewer.

Selectivity check (`cancer`):

| Profile | Matching | Pre p50 | Post p50 |
|---|---:|---:|---:|
| strict (status + phase + age) | 177 | **0.706** | 1.281 |
| status only | 963 | **0.731** | 1.279 |
| everything matches | 9,000 | 1.301 | **1.264** |

Pre-filtering pays a filter check per posting, so it wins only while the filter skips
work; at 100% selectivity it was ~3% slower.

## Alternatives

- **Post-only** (rejected as default): slower at low selectivity and it can silently
  lose recall once the matching documents fall outside the pool.
- **Pre-only** (rejected as universal): a nearly non-selective filter pays a check per
  posting for nothing.
- **Filter while collecting term frequencies** (rejected): it changes IDF and makes
  pre/post rank differently - the bug above.
- **Filter in the index traversal via block skipping** (not implemented): would be the
  next step if filters were much more selective and postings larger.

## Consequences

- The crossover measured here is near 100% selectivity; callers with a very broad
  filter should choose post mode and a suitable pool.
- The pool parameter remains because post-filtering is inherently lossy.
- Pre-filtering requires a cheap per-document filter, which the attribute columns
  provide.
- The filter benchmark and its table live in the CP8 log; re-measuring after ranking
  changes is cheap and should be repeated if the scoring path changes.
