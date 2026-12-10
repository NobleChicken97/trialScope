# CP-SERVING - stage 0 (timings, query planner, sidecar pages) and stage 1 (engine move)

Date: 2026-12-10. Scope: stages 0 and 1 of
`docs/research/SERVING-ARCHITECTURE.md` only. Stage 2 (the `PostingsSource`
trait, generic scorers, `DfCache`) was not started.

Environment: WSL2 Ubuntu, 8 vCPU, 7 GiB RAM (plus an 8 GiB swapfile present on
the host; swap use was ~30 MB before the measured rounds), Rust 1.100.1. Every
latency number below is from `target/release/browspriv-server` on the full
registry, no reranker, `k=10`, query cache cleared between requests.

Corpus rebuilt for this checkpoint because `data/parsed/full` and
`data/indexes/full` had been deleted after CP-SCALE. The v2 API snapshot on
2026-12-10 held **615,622 studies** (CP-SCALE: 615,411).

| Artefact | Value |
|---|---:|
| Store (`docs.jsonl.zst`) | 927,961,843 B (885 MiB) |
| Index | **25 segments**, 8,548,065 terms, 194,773,001 postings, 1,151.1 MiB |
| Index build | 393.27 s, peak RSS 795.7 MiB (`--memory-postings` default 8,000,000) |
| Server startup to `/healthz` 200 | about two minutes (not separately instrumented here; CP-SCALE measured 117.7 s at 98 segments) |

Both artefacts (`data/parsed/full`, 889 MiB, and `data/indexes/full`,
1.2 GiB) are left on disk for the stage-2 work.

## 1. Stage 0 changes

### 1.1 Stage timings (`crates/server/src/search.rs`)

`BROWS_PRIV_STAGE_TIMINGS=1` makes every search emit one structured JSON line,
`msg="search_stage_timings"`, with timings in microseconds and aggregate
counters. Off by default (`Instant` calls only; no output).

Stages: `parse`, `plan`, `expand`, `decode`, `merge`, `df`, `score`,
`post_filter`, `snippet`, `total`, plus `postings` (decoded postings),
`terms`, `phrases`, `dropped_stopwords`, `dropped_high_df`,
`planner_fallback`, `hits`, `k`.

The line never contains query or profile text (privacy: `docs/privacy.md`
9-17, 24-27); it is aggregate-only. `decode` includes varint decoding plus
`validate_postings`; `merge` is the incremental per-segment merge; `df` is the
union-bitmap insert, distinct-df count and the term upper bound; pre-filters
run inside `score` (as before), post-filters are their own stage.

### 1.2 Query planner (`crates/engine/src/planning.rs`, shared)

The rule, in order:

1. **Stopwords**: a plain free-text term that
   `browspriv_engine::analysis::is_stopword` reports is dropped. Medical
   exceptions (`no`, `not`, `none`, `without`, `non`, `plus`) are never
   stopwords.
2. **Very-high-df cap**: on collections of at least **1,000** documents, drop a
   term whose **mean per-field posting volume** exceeds
   `max_df_fraction` (default **0.5**) of the collection:
   `posting_volume(term) / field_count > 0.5 * doc_count`, where
   `posting_volume` is the sum of the term's posting counts over the searched
   fields (a document counted once per field; max `field_count * doc_count`).
   The volume comes from the segment dictionaries (`SegmentReader::doc_freq`),
   so planning does not decode a posting list.
3. **Never empty**: when every distinct term would be dropped, the original
   terms are kept and `fallback=true` is reported. A query is never emptied.

The rule is applied to plain, non-negated `Clause::Term` terms only. Negated
terms must keep excluding documents, field filters and phrases are already
selective, and concept expansions are weighted alternatives.

The same planner runs in the offline evaluator (`beir_eval`) and in both
`http_relevance` reference builders, supplying the same quantities from
`InMemoryIndex` (combined postings for BM25, per-field postings for
title/body BM25F). `beir_eval` defaults to the planner on and accepts
`--max-df-fraction F` and `--no-planner` to reproduce pre-planner runs.
`http_relevance` still passes: the served and evaluated top-10 remain
identical on `nfcorpus` and `scifact`.

Controls: `BROWS_PRIV_QUERY_PLANNER=off` (A/B measurement) and
`BROWS_PRIV_MAX_DF_FRACTION=F` (server).

Measured effect on the term set at 615k (11 stage lines, warmup + 10
requests): decoded postings **33,112,438 -> 9,054,487** (3.01M -> 0.82M per
query, **-73%**), scored terms 53 -> 40, stopwords dropped 13. The df cap
fired **0 times**: reading the 9k dictionary shows the largest mean per-field
fraction among the top-25 terms is `of` at 0.479, just under 0.5. The cap is a
backstop for terms even more common than any observed stopword; the stopword
list is the effective lever at 0.5. Lowering the fraction is a stage-6
decision that needs judged nDCG at scale, because the judged fixtures are
under 1,000 documents and never exercise the cap.

### 1.3 Record sidecar pages (`crates/server/src/records.rs`)

After the indexed sidecar is finalised, the builder calls `sync_data` and
`posix_fadvise(POSIX_FADV_DONTNEED)` over the whole file (Unix only; no-op
elsewhere, best effort). Only the page cache is affected; contents, the
`Indexed`/`Stream` contract and `Drop` cleanup are unchanged. libc is already
in the dependency graph through memmap2.

Verified on the 615k index: an untouched trial detail read **8,192 B from disk
in 26.8 ms**, the same detail again **0.57 ms with 0 disk bytes** and an
identical payload; two further untouched records read 8-16 KiB in 0.8-0.9 ms.
So detail lookups still work, they just re-read their record from disk the
first time. Snippet generation in the measured rounds pays the same cost:
`snippet_us` ranges from 3 to 25 ms across rounds for up to 10 results, because
each new server process reads those records back from the released sidecar
(and the OS caches the pages again as they are touched). This is the intended
trade: 4.1 GiB of sidecar pages no longer compete with the 1.15 GiB index on an
8 GiB host.

## 2. 615k measurements

Protocol (same shape as CP-SCALE): a **fresh server per round**, one warmup
search (`cardiology`, not part of the set), then 10 sequential distinct
requests against an empty query cache: 5 short searches (`diabetes`,
`melanoma`, `asthma`, `heart failure`, `"breast cancer"`), 3 long
natural-language searches (not recorded here, per the no-query-text rule;
each mixes stopwords with several clinical terms), 2 match profiles (type 2
diabetes; melanoma + pembrolizumab). Rounds alternate planner off/on so page
cache warmth is shared. Query-text latency is client wall time via `curl`.

| Round | Binary | Planner | all p50 | all p95 | all max | search p50 | search p95 |
|---|---|---|---:|---:|---:|---:|---:|
| original (first, cold pages) | 2026-12-09 binary | n/a | 341.1 | 7,209.6 | 7,209.6 | 341.1 | 7,209.6 |
| original (warm) | 2026-12-09 binary | n/a | 151.7 | 3,689.5 | 3,689.5 | 151.7 | 3,689.5 |
| base 1 | stage-0 binary | off | 123.6 | 3,085.9 | 3,085.9 | 123.6 | 3,085.9 |
| **base 2** | stage-0 binary | off | **119.6** | **2,283.3** | 2,283.3 | **119.6** | **2,283.3** |
| after 1 | stage-0 binary | on | 76.1 | 1,314.0 | 1,314.0 | 76.1 | 962.3 |
| **after 2** | stage-0 binary | on | **79.0** | **1,369.6** | 1,369.6 | **79.0** | **854.0** |

The clean A/B is base 2 vs after 2 (same binary, alternating warm rounds):
**search p50 119.6 -> 79.0 ms (-34%), search p95 2,283 -> 854 ms (-63%)**,
with **73% fewer postings decoded**. The all-request p95 is the first match
request (1.27-1.37 s): its search stage is only ~257 ms; the rest is the
one-time concept dictionary plus eligibility evaluation, unchanged by stage 0.

The original binary's first round is the cold-page case the research document
predicted: the first query after startup took **7.2 s** (index pages evicted by
the 4.1 GiB sidecar write). After that round, the same binary is a useful
warm reference but not a pure stage-0 baseline, because the source has moved
on since the 2026-12-09 build. Base vs after is the controlled comparison.

### 2.1 Stage attribution (after 2, `BROWS_PRIV_STAGE_TIMINGS=1`)

Per-query totals in ms, from the 11 emitted stage lines:

| Query | total | decode | merge | df | score | snippet | plan | postings | terms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| diabetes | 32.2 | 7.9 | 4.8 | 0.3 | 11.4 | 5.7 | 2.0 | 188,589 | 1 |
| melanoma | 9.9 | 1.7 | 0.7 | 0.0 | 1.6 | 3.6 | 2.1 | 23,423 | 1 |
| asthma | 15.9 | 2.8 | 1.1 | 0.1 | 4.2 | 5.3 | 2.2 | 49,639 | 1 |
| heart failure | 78.3 | 16.2 | 13.5 | 0.5 | 30.6 | 13.9 | 3.5 | 366,753 | 2 |
| "breast cancer" | 312.5 | 305.9* | 0.0 | 0.0 | 1.0 | 4.7 | 0.0 | 0 | 0 |
| long 1 | 853.3 | 166.9 | 98.8 | 6.5 | 562.7 | 2.8 | 15.2 | 3,851,813 | 11 |
| long 2 | 380.0 | 104.7 | 48.9 | 4.0 | 193.8 | 17.3 | 11.0 | 2,109,342 | 9 |
| long 3 | 420.7 | 78.6 | 34.3 | 2.9 | 284.7 | 9.3 | 10.7 | 1,509,918 | 10 |
| match (diabetes) | 256.9 | 133.3 | 26.7 | 1.7 | 76.7 | 14.6 | 2.2 | 926,248 | 3 |
| match (melanoma) | 16.7 | 2.0 | 0.6 | 0.0 | 1.8 | 11.4 | 0.8 | 23,423 | 1 |

\* The phrase path decodes positions inside `exact_phrase_matches`, which the
stage counters do not count as postings; its 306 ms is all phrase decode.

p50 / p95 over the 11 lines (after 2): plan 2.2 / 15.2 ms, decode 16.2 /
305.9 ms, merge 4.8 / 98.8 ms, df 0.3 / 6.5 ms, score 11.4 / 562.7 ms,
post-filter 0 / 0, snippet 9.3 / 17.3 ms.

Before planning (base 2), the same long queries decoded 8.7-11.6M postings
each (`long 1` 2,282.6 ms total: decode 612.4, merge 301.7, score 1,332.9).
So planning removes roughly two thirds of decode+merge+score on long natural
language. What remains is genuine scoring of non-stopword common terms
(`patients`, `study`, `treatment`, `type`, `2`, ...) that the 0.5 df cap does
not touch. Short queries were already decode-bound before planning
(`heart failure`: decode 27.8, score 55.6); after planning, scoring and merge
are the larger shares.

Two costs the planner cannot remove today:

- **Phrase queries.** `"breast cancer"` is 312 ms, 306 ms of it phrase-position
  decode and synthetic-index work in `exact_phrase_matches`. This is stage 4's
  phrase cursor.
- **Plan cost.** `plan_us` is 2-3.5 ms for one or two terms and 11-15 ms for
  9-11 terms: `8 fields x 25 segments` dictionary binary searches per term.
  That is ~10% of a short-query total. A per-index-version posting-volume
  cache (like the planned `DfCache`) is the obvious follow-up.

The 40 ms warm p95 gate is **not met** (854 ms search p95) and was not expected
before stage 2/3: the server still decodes and scores every posting of every
kept term. Stage 0's job was to measure where the time goes; it now does.

## 3. Stage 1 move: reader, codec and format into the engine

Pure move, no logic change:

- `crates/indexer/src/postings.rs` -> `crates/engine/src/postings.rs`
  (`doc_delta` made public because the indexer's alternative codecs use it;
  doctest path updated).
- `crates/indexer/src/segment_reader.rs` ->
  `crates/engine/src/segment_reader.rs` (unchanged).
- The format half of `crates/indexer/src/segment.rs` ->
  `crates/engine/src/segment.rs`: magic/version/layout constants,
  `SegmentError`, `crc32`, `SegmentMeta`, `SegmentManifest`, `SegmentSummary`
  and the format tests. `SegmentWriter` and its private `WriterTerm` stay in
  `crates/indexer/src/segment.rs`, which re-exports the moved names.
- `crates/engine/Cargo.toml`: `memmap2 = "=0.9.12"` (the version the indexer
  already pinned).
- `crates/indexer/src/lib.rs`: `pub mod postings` / `pub mod segment_reader`
  replaced by `pub use browspriv_engine::{postings, segment_reader};`, so
  every existing `browspriv_indexer::postings::...`,
  `browspriv_indexer::segment_reader::...` and
  `browspriv_indexer::{SegmentReader, TermEntry}` path still compiles.
  `builder`, `codec` and `attributes` imports were pointed at the engine
  explicitly.
- `crates/engine/src/lib.rs`: modules declared, crate docs updated.

No dependency cycle: `cargo tree -p browspriv-engine --edges normal` is
`browspriv-engine -> memmap2 -> libc`; the engine has no indexer dependency.

### Byte-identical proof

Built the 9k fixture (`data/parsed/v1`) with the pre-move binary
(`/tmp/index-before`) and with the post-move binary after formatting
(`/tmp/index-after2`), then compared every file's SHA-256:

```
17daf6145fb51d338ac060136d5fa622465aed48260fe8422b58b74287176a5f  attributes.bpat
c93ca7e91db704b8a28812e8c9a8af7a0516547f35810545eaf4e0e0ee834ec7  attributes.manifest.txt
8a431139327bf364c7c3a9cb78b0e4cea26dbb50eda845c407d52f0da2b618e2  index.manifest.txt
8c0a617961ba98e753d9828842e07ad42f07849c7a772c252419accd304eafc4  segments/seg-000000/manifest.txt
623e4751c2b7ee87329095a15f3f58d2e3640f9e967f67447dd1f9878635d993  segments/seg-000000/segment.bpvs
```

All five files are byte-identical before and after the move. `FORMAT_VERSION`
is still 3, `POSTINGS_PER_BLOCK` still 128, term keys unchanged.

## 4. Verification

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | pass |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| Tests | `cargo test --workspace` | 27 test binaries, 0 failures (100k differential remains `#[ignore]` as before) |
| Server parity | `cargo test -p browspriv-server --test http_relevance` | 2 passed (served == offline, nfcorpus + scifact) |
| Planner unit tests | `cargo test -p browspriv-engine planning` | 5 passed |
| Server planner tests | `stopwords_do_not_change_the_ranking`, `a_stopword_only_query_still_retrieves` | pass |
| Stage 1 bytes | 9k fixture before/after, SHA-256 | all files identical |
| Sidecar release | untouched detail: first read 8,192 B / 26.8 ms, repeat 0 B / 0.57 ms, same payload | works |
| Dependency cycle | `cargo tree -p browspriv-engine` | memmap2/libc only |

No query text, profile text or term text is written to any log by the new
instrumentation; the planner keeps dropped terms in memory only.

## 5. What did not change

- Scoring: Lucene IDF, `k1=1.2`, `b=0.75`, field weights, query-term
  summation order, doc-id tie-break, phrase score `occurrences * sum(idf)`,
  explanations summing to the score.
- Segment format v3 and the on-disk bytes.
- Pre/post filter modes and `POST_FILTER_POOL = 1000`.
- Query cache semantics and byte-bounded eviction; swap/`Arc<AppState>`.
- Record backend contract; `fadvise` only drops clean page-cache pages.
- Privacy rules.

Default behaviour when the new env vars are unset: timings off; planner **on**
(the requested stage-0 behaviour change); `fadvise` on.

## 6. Follow-ups (not in this checkpoint)

1. **Stage 2**: `PostingsSource`/`TermCursor`, `InMemoryIndex` implementation,
   generic `Bm25`/`Bm25f`/pruning, 5k/100k differential. This is where the
   854 ms p95 can start moving toward 40 ms.
2. Cache per-term posting volumes per index version to cut the 2-15 ms plan
   stage (the `DfCache`/volume cache can share a home).
3. Tune `max_df_fraction` with judged nDCG at 615k; 0.5 is inert on the
   measured terms, so it is safe but not yet useful.
4. Phrase cursor over segment positions: `"breast cancer"` spends 306 ms in
   `exact_phrase_matches`.
5. Long-query scoring (194-563 ms after planning) needs block-max WAND over
   segment blocks; the format already carries `max_tf`/`min_doc_len`.
6. Snippet reads: after the sidecar release, up to 10 record reads cost
   3-25 ms depending on which pages are already re-cached; acceptable for
   now, batchable later.
