# ADR 009: Dynamic pruning algorithm

- Status: Accepted (CP8b); server-side WAND added later (CP21 follow-up)
- Related: PRD v1.1 section 7.4, `docs/logs/CP8b.md`, `docs/logs/CP8.md`,
  `docs/benchmarks/loadtest.md`, `crates/engine/src/pruning.rs`,
  `crates/engine/src/bm25.rs`, `crates/server/src/search.rs`, ADR 007

## Context

PRD 7.4 asks for an exhaustive reference plus MaxScore, WAND and Block-Max WAND, compared
on the same queries, with exact results (the top-k must equal the exhaustive answer,
filters included). The index is a compressed block layout (ADR 007), so the pruning
algorithm must work from what a segment can offer: per-term upper bounds and per-block
statistics, not materialized per-document partial scores.

## Decision

- **`Bm25::search` is the exhaustive reference.** Every pruning strategy must return
  the same document IDs in the same order (score descending, doc ID ascending) with
  scores within `1e-6`.
- **WAND, MaxScore and Block-Max WAND are implemented** in `crates/engine/src/pruning.rs`
  over `InMemoryIndex`, all exact by construction: a document is discarded only when its
  upper bound is safely below the k-th score, and the threshold only rises. A relative
  slack (`1e-5` in f64) keeps pruning conservative against f32 score rounding.
- **Block-Max WAND is the pruning design for the disk-backed path**, because the
  segment format carries exactly the raw statistics it needs (`max tf`, `min doc
  length` per 128-posting block). The in-memory benchmark rebuilds exact block maxima
  from materialized contributions; a segment-backed retriever would use
  `Bm25::block_max_score` over `BlockMeta`.
- **The server uses document-at-a-time WAND over segment cursors** for BM25F top-k,
  re-implemented because the engine retrievers are bound to `InMemoryIndex`/`Bm25`
  while the server scores BM25F per field from immutable segments.

## Measured

Randomized differential suite, 200 cases (50-500 documents, Zipf-ish 30-term
vocabulary, k in {1, 5, 10, 50}), every case asserting identical top-k to exhaustive:

| Strategy | Documents scored |
|---|---:|
| WAND | 23,335 |
| MaxScore | 24,655 |
| BMW | 22,584 |

BMW scores 3.2% fewer documents than WAND (asserted `bmw_total <= wand_total`).

Trial index (9,000 trials, k=10, k1=1.2 b=0.75), totals over the four queries
`cancer`, `diabetes`, `breast cancer`, `asthma`:

| Strategy | Documents scored |
|---|---:|
| Exhaustive | 5,981 |
| WAND | 4,201 |
| MaxScore | 292 |
| BMW | 3,494 |

BMW prunes 17% of WAND's scored documents. Wall time is noisy in WSL2 (p95 swings 2x
between invocations); at p50 BMW was ~1.8x faster than exhaustive on `cancer` and
~1.9x on `breast cancer`, roughly level with WAND.

Server effect (`docs/benchmarks/loadtest.md`, cache-cold 300-title mix):

| Rate | p50 before -> after | p95 before -> after |
|---:|---|---|
| 10 rps | 52.80 -> 10.47 ms | 118.75 -> 25.50 ms |
| 50 rps | 107.82 -> 11.16 ms | 248.58 -> 26.09 ms |

## Alternatives

- **MaxScore as the server algorithm** (rejected for the segment path): it scores far
  fewer documents in memory, but it relies on exact per-document partial scores; a
  block-level bound is what a compressed segment can offer. Kept in the engine as a
  comparison.
- **WAND alone** (rejected as the disk design): no block bound, so it scores more
  documents on the same data.
- **Exhaustive only** (rejected): too slow, and the pruning comparison is part of the
  project's point.
- **Pruning aware of filters** (implemented in the differential tests): a filtered
  document must never be counted as a hit; the tests include filters.

## Consequences

- Exactness is enforced by differential tests rather than argued; any future pruning
  change must keep them green.
- Pruning bookkeeping can offset savings on small corpora, so `docs scored` is the
  reliable metric, not wall time.
- BMW on the segment-backed server path is still future work; the statistics are on
  disk, the segment-backed cursor is not.
- The server's WAND keeps a regression fixture pinning a representative top-10 and a
  check against the exhaustive ranking for free-text, filtered and phrase queries.
