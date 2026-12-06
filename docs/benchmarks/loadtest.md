# browsPriv server load test

Recorded: 2026-12-06T06:56Z by `scripts/loadtest.sh` (open-loop generator
`crates/tools/src/bin/loadgen.rs`, PRD section 12 Claim B).

## Environment

| Item | Value |
| --- | --- |
| Machine | Intel Core i5-10300H (4 cores / 8 threads), 16 GB RAM, Windows host |
| Runtime | WSL2 Ubuntu; the VM is capped at 8 GB (7 GiB visible) and shares the laptop CPU |
| Build | Rust 1.100.1, release profile (`lto = "thin"`, symbols stripped) |
| Data | Tier 1 fixture: `data/indexes/v2` (9000 trials, 2 segments), `data/parsed/v1`, `data/eligibility/v1` |
| Server | `target/release/browspriv-server` (built 2026-12-06T06:53Z) on `127.0.0.1:8080`, defaults except rate limiting raised |
| Generator | `target/release/loadgen`, same machine as the server |

WSL2 is virtualized and its filesystem and networking go through a VM boundary,
so absolute numbers are laptop-in-WSL2 numbers, not bare-metal Linux numbers.
The generator and the server compete for the same 8 threads, which flattens the
high-rate numbers in both directions: less CPU for the server, but also less
scheduler noise than a networked generator would add.

## Method

- **Open-loop arrivals.** Requests are scheduled at a fixed rate and a slow
  response never delays the next arrival, so p99 does not hide a long tail
  (no coordinated omission). Latency is measured from send to the last byte of
  the response body; queueing before the send is reported as `max queue wait`.
- **Query mix.** 20 brief titles sampled evenly from the parsed trial store,
  one per request round-robin. Lengths: mean 94 chars,
  min 42, max 186. `k=10`.
- **Rates.** 10, 50, 100 requests/s, 30 s each,
  concurrency bound 64 in-flight requests, one keep-alive connection per worker.
- **Warmup.** Each query was requested three times before the first rate, so
  these are warm numbers; the cold row below is the uncached first request.
- **Rate limiting** was raised for the test (default is 20 req/s with burst 40);
  every other server setting is the default.
- **Percentiles** are nearest-rank over successful (2xx) responses; `errors` counts
  transport failures and non-2xx responses.
- **RSS** is `process_resident_memory_bytes` from `/metrics` (second field of `/proc/self/statm`).

## Cold start

| Measurement | Value |
| --- | --- |
| Server start to `/healthz` 200 | 758 ms (includes loading index, store and rules) |
| First search request after start | 55.11 ms (HTTP 200) |
| RSS after warmup | 237 MiB |

## Latency by arrival rate

| Target rate | Achieved QPS | p50 (ms) | p95 (ms) | p99 (ms) | p99.9 (ms) | max (ms) | mean (ms) | errors | mean in-flight | max queue wait (ms) | RSS (MiB) | cache hit/miss |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 10.0 | 0.43 | 0.66 | 0.89 | 1.22 | 1.22 | 0.46 | 0 | 0.00 | 3.63 | 237 | 300/0 |
| 50 | 50.0 | 0.45 | 1.05 | 1.32 | 1.60 | 1.73 | 0.52 | 0 | 0.03 | 3.66 | 237 | 1500/0 |
| 100 | 100.0 | 0.39 | 0.58 | 0.68 | 0.84 | 1.00 | 0.41 | 0 | 0.04 | 3.94 | 238 | 3000/0 |

Raw generator output per rate (JSON):

```
{"concurrency": 64, "count": 300, "duration_s": 30.0, "elapsed_s": 30.0, "errors": 0, "max_ms": 1.2248999999999999, "max_queue_wait_ms": 3.6318, "mean_inflight": 0.0046345200000000005, "mean_ms": 0.463452, "mix_size": 20, "p50_ms": 0.4317, "p95_ms": 0.6597999999999999, "p999_ms": 1.2248999999999999, "p99_ms": 0.889, "qps": 10.0, "scheduled": 300, "statuses": {"200": 300}, "target_rate_rps": 10.0, "transport_errors": 0}
{"concurrency": 64, "count": 1500, "duration_s": 30.0, "elapsed_s": 30.0, "errors": 0, "max_ms": 1.734, "max_queue_wait_ms": 3.6564, "mean_inflight": 0.025878426299999983, "mean_ms": 0.5175685260000001, "mix_size": 20, "p50_ms": 0.44539999999999996, "p95_ms": 1.0494, "p999_ms": 1.6014, "p99_ms": 1.3225, "qps": 50.0, "scheduled": 1500, "statuses": {"200": 1500}, "target_rate_rps": 50.0, "transport_errors": 0}
{"concurrency": 64, "count": 3000, "duration_s": 30.0, "elapsed_s": 30.0, "errors": 0, "max_ms": 0.998, "max_queue_wait_ms": 3.9405000000000006, "mean_inflight": 0.040604751599999996, "mean_ms": 0.4060475159999998, "mix_size": 20, "p50_ms": 0.3917, "p95_ms": 0.5835, "p999_ms": 0.8388, "p99_ms": 0.6832, "qps": 100.0, "scheduled": 3000, "statuses": {"200": 3000}, "target_rate_rps": 100.0, "transport_errors": 0}
```

## Supplementary runs: cache-cold mix

300 distinct titles (more than the 256-entry query cache), so nearly
every request misses the query cache and these numbers reflect the search path
rather than a cache lookup. Same duration and concurrency bound as above.

| Target rate | Achieved QPS | p50 (ms) | p95 (ms) | p99 (ms) | p99.9 (ms) | max (ms) | mean (ms) | errors | mean in-flight | max queue wait (ms) | RSS (MiB) | cache hit/miss |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 10.0 | 52.80 | 118.75 | 155.37 | 181.01 | 181.01 | 57.22 | 0 | 0.57 | 4.67 | 343 | 1/299 |
| 50 | 49.8 | 107.82 | 248.58 | 303.43 | 380.17 | 391.42 | 119.23 | 0 | 5.93 | 8.91 | 485 | 0/1500 |

These runs are the honest counterweight to the cached table: a search over
full trial titles costs tens to hundreds of milliseconds per request on
this laptop, so the cached table is not evidence that the search path meets
the PRD p95 target of 40 ms. Investigating why is engine/server scope, not
this load-test's.

## Max sustainable rate

**At least 100 req/s**: every request at the highest tested rate succeeded,
p95 stayed at 0.58 ms and no request waited in the queue.
The knee was not found - the script did not probe above the highest rate,
so this is a lower bound, not a measured ceiling.

That bound is for the cached path only. On the cache-cold mix the search
path itself is the bottleneck: at 10 req/s p95 was 118.75 ms (p50 52.80 ms),
and at 50 req/s the run saturated (49.8 QPS achieved,
p50 107.82 ms, p95 248.58 ms, mean in-flight 6).

## Caveats

- A 20-query mix fits in the server's 256-entry query cache, so after warmup
  these latencies are the cached serving path. The cold row shows one uncached
  request; the cache hit/miss columns show how much of each run was cached.
- One run per rate, no confidence intervals. Treat differences under a few
  milliseconds as noise on a shared laptop.
- The server logs one JSON line per request; that logging cost is included.

## Reproduce

```bash
bash scripts/loadtest.sh
```

Overrides: `RATES`, `DURATION`, `CONCURRENCY`, `MIX_SIZE`, `K`, `ADDR`,
`EXTRA_MIX_SIZE`, `EXTRA_RATES`, `SKIP_BUILD`.

## After: pruned top-k, top-k-only explanations, byte-bounded cache

Recorded: 2026-12-06T07:15Z by `scripts/loadtest.sh` on the same machine and
data as the tables above. The machine is shared with another build worker, so
single runs are noisier than the recorded baseline; percentages are
nearest-rank over successful responses, as before.

### Where the cold path spent its time (before)

`std::time::Instant` around the stages of `crates/server/src/search.rs`,
averaged over 100 cache-cold requests at 10 rps:

| Stage | Average per request |
| --- | ---: |
| rank (whole retrieval) | 41.0 ms |
| postings decode + per-field merge | 12.3 ms (105k postings) |
| matched-document set build | 5.2 ms |
| scoring every posting + one `TermExplanation` per hit | 22.1 ms (94.6k entries) |
| top-k select and sort | 0.31 ms |
| snippet + result payload | 0.28 ms |
| query-cache clone on insert | 0.09 ms |
| query parse | 0.007 ms |

Snippets were already generated for the top-k only (0.28 ms) and the sort was
cheap. The cost was scoring and explaining every matching document, the
`BTreeMap` posting merge, and the `BTreeSet` matched-document union.

### What changed

- `crates/server/src/search.rs`: retrieval is now document-at-a-time WAND
  over per-term cursors (the pruning design of `browspriv_engine::pruning`,
  re-implemented over segment postings: the engine retrievers are bound to
  `InMemoryIndex`/`Bm25`, while the server scores BM25F per field). Each term
  cursor carries a safe upper bound; the pivot logic skips documents whose
  bound cannot reach the current k-th score.
- Explanations and matched fields are built only for documents the bounded
  top-k heap accepts, not for every match.
- Per-field `BTreeMap` merges became linear merges of the already sorted
  segment posting lists; the matched-document union and the required/excluded
  sets became a dense document-id bitmap (exact distinct counts, O(1)
  membership).
- `crates/server/src/state.rs` / `routes.rs`: the query cache is bounded by
  bytes (32 MiB) as well as by 256 entries, evicts oldest-first instead of
  clearing, and stores `Arc<Vec<SearchResult>>` shared with the response, so a
  cache hit or insert no longer deep-clones the result set.

### Before / after

"Before" is the tables above (recorded 06:56Z); "after" is this run. Both
cache-cold runs still use 300 distinct titles (cache hit/miss 1/299 and
0/1500), so they measure the search path, not cache lookups.

| Mix | Rate (rps) | p50 ms before → after | p95 ms before → after | p99 ms before → after | RSS MiB before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| cached, 20-query | 10 | 0.43 → 0.36 | 0.66 → 0.59 | 0.89 → 0.78 | 237 → 183 |
| cached, 20-query | 50 | 0.45 → 0.38 | 1.05 → 0.63 | 1.32 → 0.94 | 237 → 185 |
| cache-cold, 300-title | 10 | 52.80 → 10.47 | 118.75 → 25.50 | 155.37 → 33.90 | 343 → 201 |
| cache-cold, 300-title | 50 | 107.82 → 11.16 | 248.58 → 26.09 | 303.43 → 35.04 | 485 → 231 |

The cache-cold p95 is now below the PRD section 9 target of 40 ms at both
rates, and the 50 rps run no longer saturates (achieved 50.0 QPS, mean
in-flight 0.62, vs 49.8 QPS and 5.93 before). RSS after warmup is 183 MiB
instead of 237 MiB, and the query cache is capped at 32 MiB of results.

A same-session rerun of the old build measured 64.48/165.36 ms p50/p95 at
10 rps (close to the recorded 52.80/118.75) but saturated at 50 rps with
818.93/1956.87 ms under extra machine load, so compare the recorded baseline
row by row, not the rerun.

### Correctness

`cargo test -p browspriv-server`: 68 passed. The new regression fixture
`representative_query_keeps_its_top_10` pins the top-10 of a representative
query captured from the pre-change build, and
`pruned_top_k_matches_exhaustive_ranking` checks the pruned k=10 ranking
against the exhaustive ranking (k larger than the corpus) for free-text,
filtered and phrase queries.
