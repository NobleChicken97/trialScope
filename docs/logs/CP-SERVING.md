# CP-SERVING - stages 0-2 (timings/planner/sidecar, engine move, PostingsSource)

Dates: 2026-12-10 (stages 0 and 1), 2026-12-11 (stage 2). Scope: stages 0,
1 and 2 of `docs/research/SERVING-ARCHITECTURE.md`. Stage 2 (the
`PostingsSource` trait, generic scorers, exact `DfCache`, segment block
cursors and the server swap) is section 7.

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

## 7. Stage 2 - one `PostingsSource`, block cursors, served Block-Max WAND

Date: 2026-12-11. Scope: stage 2 of
`docs/research/SERVING-ARCHITECTURE.md` (the trait, generic scorers, the exact
document-frequency cache, the segment source and the server swap). Stage 3
(segment differential as a separate checkpoint) is folded in here because the
trait cannot be proven without it; stage 4's phrase cursor and stage 5's server
swap ship with it, because the stage-0 measurement showed the phrase path and
the server's duplicate retriever were part of the same tail.

Environment unchanged: WSL2 Ubuntu, 8 vCPU, 7 GiB RAM, Rust 1.100.1, the same
25-segment 1,151.1 MiB index from stage 1 (`data/indexes/full`).

### 7.1 What ships

New engine modules:

- `crates/engine/src/source.rs` - `PostingsSource`, `TermCursor`,
  `TermContribution`, `CursorStats`, `SourceError`, the exact `DfCache`, and
  the `InMemoryIndex` implementation (cursors borrow the existing
  `&[Posting]` slices, zero copy).
- `crates/engine/src/segment_index.rs` - `SegmentIndex` over `&[SegmentReader]`
  with contiguous document ranges, a block-at-a-time `SegmentTermCursor`, the
  exact global-df union scan, the phrase scan and the startup prewarm.
- `crates/engine/src/bm25f_retriever.rs` - the served BM25F retriever:
  document-at-a-time Block-Max WAND over any source, required/negated sets, a
  pre-filter closure, explanations and phase counters.
- `crates/engine/src/scoring.rs` - `inverse_document_frequency`,
  `length_norm`, `saturation`, `contribution`, `block_contribution`, the one
  formula every path evaluates.

Generic refactor: `Bm25`, `Bm25f`, `Wand`, `MaxScore` and `BlockMaxWand` are
now generic over `S: PostingsSource` with `InMemoryIndex` as the default type
parameter, so every existing call site (`beir_eval`, `rerank_eval`, the
engine's own tests) compiles unchanged. The 100k differential runs through
the generic pruning code, which is the proof the refactor is mechanical.

Reader additions (no format change): `SegmentReader::blocks_for_term`,
`posting_slice`, `decode_block`, `decode_block_with_positions`,
`posting_doc_ids`; the codec gains `decode_block`,
`decode_block_with_positions` and `decode_doc_ids`. Blocks are addressed by the
byte offset and first document id already stored in `BlockMeta`, so a cursor
decodes a block without reading the blocks before it.

Deleted from `crates/server/src/search.rs`: `Retriever`, its `TermCursor`,
`merged_field_postings`, `merge_postings`, `merged_frequencies`, `DocBitmap`,
`HitKey`/`RankedHit`/`TopK`, `inverse_document_frequency`,
`exact_phrase_matches`, `filler_token`. Kept: the planner, metadata and
attribute filters, explanation mapping, snippets, the reranker, the query
cache, the swap and the record sidecar. `search.rs` fell from 3,310 to 2,562
lines while gaining the engine call and the new stage counters.

### 7.2 Design

#### 7.2.1 The seam

```text
PostingsSource::bm25f_cursor(term, fields, query_weight, idf, params, weights)
        -> TermCursor { doc_id, advance, advance_to, contribution,
                        upper_bound, block_bound, block_end,
                        explain, matched_fields, stats, error }
```

The bound contract is stated in the trait: at any document `d`, `block_bound`
dominates every document from `d` through `block_end`, and `upper_bound`
dominates the whole list. Every pruning decision relies on it and nowhere else.

`InMemoryIndex` implements the trait with borrowed slices; the segment source
implements it by decoding one 128-posting block per field at a time. The same
`Bm25f` scorer and the same pivot loop therefore run over both, which is what
makes served and evaluated ranking one path.

#### 7.2.2 Segments hold contiguous, ascending ranges

The builder requires dense, increasing document ids and flushes in document
order, so a term's postings across segments are globally sorted and disjoint: a
cursor walks the current segment, then the next, with whole-segment skips. No
k-way merge exists.

One format detail surfaced here and is worth recording: the v3 header stores
the **cumulative** document count at flush time, not the segment's own count.
Segment `s` therefore covers `[segment[s-1].doc_count, segment[s].doc_count)`.
`SegmentIndex::new` derives the ranges that way and validates that their total
equals the store's field-length table; a mismatch now fails server startup.

#### 7.2.3 Exact global document frequency

The dictionary has per-field `doc_freq` only; IDF needs the union over fields.
`DfCache` computes the exact union once per term: one streaming pass over the
term's field lists, document ids into a reusable bitset, one `popcount`. The
cache is bounded (65,536 terms, cleared as a whole when full), in memory, keyed
by the `AppState` it lives in, and never logged or persisted, so a swap installs
a fresh one.

At startup the server prewarms the top 4,096 terms **per segment** by posting
volume: 4,581 distinct terms covering 6,846,308 postings, 20.4-36.4 s depending
on page-cache state. That is a one-time startup cost and it doubles as the
index's page-cache warmup. Measured effect: every df lookup of the 10-query set
was a cache hit (`df_scans 0`, `df_hits 44` across the 11 stage lines).

The dictionary alone cannot produce this number: a union needs the document
ids, so a "compute every term at open" variant would need ~8.5M string-keyed
entries in memory (hundreds of MB, over the idle budget) or a new on-disk
artifact. The lazy cache plus prewarm keeps the format untouched and the memory
bounded; a sidecar remains a separate, explicit decision.

#### 7.2.4 Block-Max WAND data is already on disk

v3 stores, per 128-posting block of every field/term: `first_doc_id`,
`byte_offset`, `max_tf`, `min_doc_len`. `BlockMeta` is unchanged. The cursor
turns `max_tf`/`min_doc_len` into a query-time bound with the same formula
BM25F scores with (`block_contribution`), per field, and sums the fields for a
document. There is no format change, no new field, and `FORMAT_VERSION` is
still 3.

The term's global upper bound is computed over **every segment's** block
metadata at cursor construction (one metadata walk per term and field, no
posting decode). A first version used the current segment's blocks only; the
differential caught it (section 7.4).

The pivot uses term-level bounds; block-level bounds drive the block skip
(`block_bound < threshold` for the pivot, `skip_bound < threshold` for the
whole range that keeps the same blocks). This is WAND plus block skipping, not
the full Block-Max WAND pivot of Ding & Suel; section 7.7 says why that matters
for the long-query tail.

#### 7.2.5 Phrases

The synthetic `InMemoryIndex` per request is gone. A phrase is materialised
once from field-local positions: for each position-storing field and segment,
the phrase terms' position lists are intersected by document, the positions are
interleaved in order, and consecutive runs are counted. Occurrences may
overlap; the contribution stays `occurrences * sum(idf)`; the reported field is
the first matching field in snippet-priority order. The phrase cursor is also
its own required set (a document without the phrase is not at the cursor), so
one positions pass serves both scoring and the requirement.

`"breast cancer"` fell from **312.5 ms to 33.6-35.3 ms** (the stage-0 path
built and tokenised synthetic text for every candidate document).

#### 7.2.6 The server

`rank_candidates` parses and plans, expands clauses into the engine's
`QueryPlan`, builds a `SegmentIndex` from the request's `Arc<AppState>`
snapshot, and calls `retrieve` with an `accept` closure that runs the metadata
filters, the attribute pre-filter and the record-derived country filter. The
engine applies required/negated sets before the top-k offer, so the threshold
only reflects returnable documents, exactly as before. Post-filter mode keeps
ranking `POST_FILTER_POOL = 1000` documents before filtering.

Explanations map `TermContribution` to `TermExplanation` (field names from the
indexer's `Field`), and the contributions still sum to the returned score.
Stage timings keep their field names and gain `blocks`, `docs_scored`,
`df_scans`, `df_hits`, `explain_us`; `merge_us` is structurally zero now.

The WAND loop caches each cursor's current document once per iteration and
orders cursor indices instead of re-reading `doc_id()` in every comparison.
That change alone took the long class from 250/574/254 ms to 155/339/159 ms,
about 1.65x.

### 7.3 One relevance change, stated plainly

A term that comes from a field filter (`condition:`, `intervention:`,
`title:`) now gets the **global union** IDF, like every other term, instead of
an IDF computed over the filter's fields only. The old `Retriever` built the
document frequency from the field subset the spec named, which gave such terms
a higher IDF than the offline evaluator (which always uses the combined
postings). Free-text terms were unaffected (they already used all fields). This
is a correction toward served == evaluated, not an optimisation; it changes
scores for field-filter queries. No judged fixture uses field filters, so there
is no nDCG evidence for it here, and the parity tests pin the free-text path
only. It should be confirmed on the judged corpus before stage 6 tuning.

### 7.4 Two bugs the segment differential found

Both were caught by `crates/engine/tests/segment_parity.rs`, which compares the
segment source against the in-memory reference on 2,000 random queries and
checks every cursor bound against every posting it covers.

1. **A per-segment term bound is not a bound.** The cursor's `upper_bound` was
   computed from the first segment that held the term. Later segments can hold
   a larger `max_tf` or a shorter document, so WAND skipped documents that
   belonged in the top-k (`"beta"` ranked doc 18 over doc 21 at k=1). Fixed by
   walking every segment's block metadata once per cursor. The differential
   that reproduced it now passes; the identical mistake in another cursor
   implementation would be caught the same way.
2. **A stale posting after the last segment.** When a cursor jumped to a
   document the term did not reach, `advance_to` could leave the last decoded
   posting in place after the term disappeared from the remaining segments,
   so the cursor never advanced again (an infinite loop on a multi-segment
   fixture). Fixed by clearing the cursor's state when no later segment holds
   the term; the loop guard that found it was removed with the fix.

### 7.5 Correctness evidence

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | pass |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| Workspace tests | `cargo test --workspace` | green: engine 161 (1 ignored), server 147, segment parity 4, HTTP relevance 2, all other binaries green |
| Server parity | `cargo test -p browspriv-server --test http_relevance` | 2 passed: served == offline on nfcorpus and scifact, 0 differing queries, 0 score mismatches |
| Engine reference parity | `cargo test -p browspriv-server --lib ranking_matches_the_engine_bm25f_reference` | pass (same order, scores within 1e-5) |
| Engine differential | `cargo test --release -p browspriv-engine -- --ignored` | 100,000 randomized queries vs exhaustive: 0 mismatches (28.5 s) |
| Segment differential | `cargo test -p browspriv-engine --test segment_parity` | 4 passed: cursor stream == stored postings, every bound dominates its postings, 2,000-query segment-vs-memory differential, exact union df (20, not the 40 per-field sum) |
| Index format | `FORMAT_VERSION`, `POSTINGS_PER_BLOCK`, writer | still 3 and 128; no writer code changed in this stage; reader accessors only |
| Swap | `swap::tests` inside the workspace run | 3 passed (concurrent readers across swap, failed reload keeps the old index, rollback) |
| v2 read compatibility | server on `data/indexes/v2` (9k, format 2) + `data/parsed/v1` | 200 on a plain and a quoted query, 3 hits each, 2.1-4.8 ms |
| Privacy | stage line and prewarm line content | counters only; a grep of a measured round's log for query terms (`breast`, `diabetes`, `melanoma`, `pembrolizumab`, ...) returns 0 matches |

### 7.6 615k measurement

Protocol identical to section 2: a fresh server per round, one warmup search
(`cardiology`, not in the set), then 10 sequential distinct requests against an
empty cache: 5 short searches (identical text to stage 0), 3 long
natural-language searches, 2 match profiles. k=10, no reranker, planner on,
record-sidecar pages released, Block-Max WAND on. The long query texts were
never recorded (the privacy rule), so the three long queries here are new ones
of the same shape: 13-18 tokens mixing stopwords with clinical terms.

| Round | Server variant | all p50 | all p95 | search p50 | search p95 |
|---|---|---:|---:|---:|---:|
| stage-0 after 2 (2026-12-10 binary) | planner on | 79.0 | 1,369.6 | 79.0 | 854.0 |
| 2c | stage 2, planner on | **33.8** | **936.7** | **33.8** | **339.4** |
| 2d | stage 2, repeat | 35.1 | 911.2 | 35.1 | 338.4 |
| 2e | stage 2, `BROWS_PRIV_MAX_DF_FRACTION=0.05` (measurement only) | 35.0 | 905.6 | 35.0 | 122.6 |

The all-request p95 is the first match request in every round; its candidate
search is 75-77 ms (round 2c/2d stage line), down from ~257 ms at stage 0, and
the rest is the one-time concept dictionary plus eligibility evaluation, which
stage 2 does not touch.

#### Identical short queries

| Query | stage-0 after 2 | 2c | 2d |
|---|---:|---:|---:|
| `diabetes` | 32.2 | 23.5 | 23.5 |
| `melanoma` | 9.9 | 9.9 | 10.4 |
| `asthma` | 15.9 | 12.1 | 13.5 |
| `heart failure` | 78.3 | 34.0 | 34.9 |
| `"breast cancer"` | 312.5 | 33.6 | 35.3 |
| **p50 / p95 of the five** | 32.2 / 312.5 | 23.5 / 34.0 | 23.5 / 35.3 |

All five short queries now meet the 40 ms gate, including the phrase query,
which is 8.9-9.3x faster.

#### Long natural-language class, by shape

| Round | long 1 | long 2 | long 3 | postings decoded (long 1/2/3) |
|---|---:|---:|---:|---:|
| stage-0 after 2 | 853.3 | 380.0 | 420.7 | 3.85M / 2.11M / 1.51M |
| 2c | 155.0 | 339.4 | 159.4 | 2.58M / 4.12M / 2.47M |
| ns per posting, stage 0 / 2c | 222 / 60 | 180 / 82 | 279 / 64 | |

Per posting touched the engine path is 2.5-3.5x cheaper; the class is still
155-340 ms because the measured long queries decode 2.5-4.1M postings, and the
pivot scores 61k-196k documents to fill k=10.

#### Stage attribution (round 2c, ms; p50/p95 over the 10 lines)

| Stage | p50 | p95 | Note |
|---|---:|---:|---|
| plan | 1.3 | 6.9 | 8 fields x 25 segments dictionary lookups per term |
| expand | 0.0 | 0.0 | plan construction only |
| df | 0.0 | 28.5 | required sets, cursor construction and first blocks; the phrase query is 28.5 ms of position scan |
| decode | 3.1 | 47.4 | block decode, a subset of the score stage |
| score | 27.9 | 310.7 | pivot loop, pre-filters and explanations (explain 0-1 ms, k<=10) |
| snippet | 5.7 | 19.2 | record reads for <=10 results |
| **total** | **33.8** | **339.4** | client time agrees within 1 ms |

Totals over the 11 lines: 10.78M postings, 88.5k blocks, 571k documents
scored, 0 df scans, 44 df cache hits.

Memory and startup: startup 88-101 s including the 20-36 s prewarm (CP-SCALE
measured 117.7 s at 98 segments); idle RSS 2.02 GiB, 2.16 GiB after the ten
queries, VmHWM 2.22 GiB. CP-SCALE recorded 2.06 GiB idle and 2.28 GiB after ten
queries, so the stage-2 process is flat to slightly lower; the plan's 1.9 GiB
after-query target is missed by 0.26 GiB, the delta being resident index pages
the prewarm touches plus the record mapping, not retained per-query structures.

### 7.7 Verdict

**The 40 ms warm p95 gate, measured with the CP-SERVING protocol over all ten
requests, is not met: search p95 is 339.4 ms (round 2c), 338.4 ms on repeat
(2d).** Two things are true at once:

1. **The short-query class meets the gate.** Every short query, on identical
   text, is at or below 35.3 ms (p95 34.0), and the phrase query is 9x faster
   than stage 0. The cursor, the exact df cache and the block skip are doing
   what stage 2 promised for that class.
2. **One class is left: long natural-language queries.** They are 155-339 ms,
   and the stage attribution puts 139-317 ms of that in the score stage:
   61k-196k documents are scored per query at ~1.6-2.3 us each, because with
   k=10 and 8-12 terms of middling-to-high document frequency the prefix of
   term bounds reaches the low k-th score at the first cursor, so the pivot
   degenerates to "score the lowest-document cursor's documents". Decode is
   only 28-54 ms of the total; the cost is the number of fully scored
   documents, not reading them.

The measured lever confirms the diagnosis: lowering the planner's df cap to
0.05 (round 2e, not a shipping change; it needs judged nDCG) removes the
highest-frequency terms, cuts the long class to 50/123/98 ms and the decoded
postings from 10.3M to 3.2M. Even then p95 is 122.6 ms, so planning alone does
not close the gap.

What would close it, in the order I would try:

1. **Validate and ship an IDF/df floor in the planner** (stage 6's judgement
   call): round 2e shows a 2.8-3.4x cut on the long class and no change on the
   short queries.
2. **True Block-Max WAND pivot selection**: accumulate block bounds in the
   pivot scan, not only in the skip, so the pivot moves past the documents
   whose blocks cannot reach the threshold. The format already carries the
   data; this is the remaining algorithmic gap between "WAND + block skip" and
   the literature's BMW.
3. **A flatter per-document cursor**: one active block per term (merging
   fields into a per-document tf vector) instead of per-field state, and a
   cached `(doc, contribution)` per cursor. The loop already cut its
   per-iteration overhead 1.65x; the remaining ~1.6-2.3 us/doc has the same
   shape.
4. Re-measure with the planner floor and (2)/(3) together; only then decide
   whether 40 ms p95 is reachable for this query class or has to be restated
   per class.

The gate is not claimed. What stage 2 establishes is the structural part: one
scoring path with two sources, an exact global IDF, block-at-a-time reads, no
per-query posting materialisation, the duplicate retriever deleted, and parity
(offline evaluator, HTTP judged corpus, 100k engine differential, 2k segment
differential) green.

## 8. Stage 3 - true Block-Max WAND pivot: exact, at parity, not the gap-closer

Date: 2026-12-11. Scope: use the block bounds *inside* the pivot selection, not
only in the skip, and re-measure the long natural-language class at 615k. The
result: the pivot is genuinely block-aware and exact, and the final version is
latency-neutral to slightly positive (long p95 median 324.4 ms vs 338.9 at
stage 2). It does **not** reduce the number of scored documents on this
workload, so the 40 ms gate remains unmet.

### 8.1 What changed

`crates/engine/src/bm25f_retriever.rs`:

- `ScoredCursor` caches `block_end` and `block_bound`; `refresh_block`
  updates them only when the cursor crosses a block, so the pivot loop does
  not call the trait for every comparison.
- `pivot` runs a block-aware pass and, when that pass finds no crossing, the
  whole-list WAND pass as the exact fallback. Only the whole-list pass's
  `None` stops the retrieval.
- `pivot_block_max` treats the bound as a step function over document ids. It
  changes at a cursor document and at `block_end + 1`. When the first
  document's block bounds cannot reach the threshold, the pass sweeps the
  block-end events in id order until the accumulated bound reaches it; the
  first such event is the pivot. Every document below it has a smaller bound
  and is skipped.
- The correctness trap: sampling only the *cursor documents* is unsafe. A
  block can end at 156 while the next posting is at 159; 159 may reach the
  threshold even though no cursor is positioned there. The first version did
  exactly that and the server's exhaustive differential caught it (case 60,
  top-10 mismatch: a 4.98588 document was skipped for a 4.86307 one). The
  block-end events close the hole. Two unit tests pin the behavior:
  `block_pivot_samples_the_block_end_between_cursor_documents` and
  `block_pivot_uses_block_bounds_and_falls_back_to_the_list_bound`.

No format change; `FORMAT_VERSION` is still 3 and the writer is untouched.

### 8.2 Correctness evidence

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | pass |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| Workspace tests | `cargo test --workspace` | green: engine 163 (1 ignored), server 147, all other binaries green |
| Engine differential | `cargo test --release -p browspriv-engine -- --ignored` | 100,000 randomized queries vs exhaustive: 0 mismatches (28.7 s) |
| Segment differential | `cargo test -p browspriv-engine --test segment_parity` | 4 passed: cursor stream, bound dominance, 2,000-query segment-vs-memory, exact union df |
| Server parity | `cargo test -p browspriv-server` | 147 passed, including `pruned_top_k_matches_exhaustive_ranking_with_and_without_filters`: 200 random queries x filters, 0 mismatches |
| Index format | `FORMAT_VERSION`, writer | still 3 and 128; reader-side only |

The server parity test is the one that caught the unsafe sampling; it is green
after the block-end event sweep.

### 8.3 615k measurement

Protocol identical to section 7.6: a fresh server per round, one warmup search
(`cardiology`), then the same 10 sequential distinct requests against an empty
cache: 5 short searches, 3 long natural-language searches, 2 match profiles.
k=10, no reranker, planner on, record-sidecar pages released, Block-Max WAND
on. The three long query texts are the same as stage 2's (kept only in the
local measurement script, never in the repository).

| Round | short p50 | short p95 | long p50 | long p95 | search p95 |
|---|---:|---:|---:|---:|---:|
| 2c (stage 2) | 23.5 | 34.0 | 159.4 | 339.4 | 339.4 |
| 2d (stage 2 repeat) | 23.5 | 35.3 | 160.6 | 338.4 | 338.4 |
| 3m (true BMW, final) | 22.7 | 35.9 | 159.9 | 324.4 | 324.4 |
| 3n (repeat) | 22.5 | 38.2 | 161.2 | 322.9 | 322.9 |
| 3o (repeat) | 21.4 | 36.4 | 159.4 | 333.3 | 333.3 |

Short queries still meet the 40 ms gate. The long class does not; its median
p95 is 324.4 ms against 338.9 at stage 2, a ~4% improvement. The gain comes
from the cached block bounds and from not re-reading the cursor on every
advance, not from extra pruning: postings and blocks are unchanged
(2,575,437 / 4,123,580 / 2,472,688 postings and 20,933 / 33,458 / 20,461
blocks), and so is `docs_scored` (below).

The decisive number is `docs_scored`. On the three long queries it is exactly
the same in every round: **81,553 / 196,023 / 61,264**. The block-aware pivot
changes which ranges are skipped on the way, not how many documents are
scored. That is why it cannot move the score stage: the sequence of pivots is
different but the set of documents whose bounds reach the k-th score is
identical. Short-query `docs_scored` is identical too (97,999 / 7,940 /
26,804 / 78,584 / 5,501).

Stage attribution (round 3n, ms): score p95 306.3 (long 1/2/3: 136.3 / 306.3
/ 135.0), decode p95 47.6 (27.6 / 47.6 / 29.0), plan p95 6.4, snippet p95
17.6. The shape is stage 2's: 135-306 ms of the 152-323 ms long-query total
is scoring 61k-196k documents at ~1.6-1.7 us each. Decode is 28-48 ms and is
not the problem.

A temporary diagnostic (removed before the final build) explains why the
bounds cannot prune. On these queries `skip_block` never fires: at every
pivot document the combined block bound is already at or above the current
k-th score. For the long class, 63-64% of the scored documents had a bound
margin of 20+ points above the threshold at decision time, and the average
margin was ~40 points. The block bound is loose because `max_tf` is the
maximum over 128 postings and `min_doc_len` is the minimum over the whole
block: one high-tf, short document inflates the bound for the other 127.
Tightening the bound, not reordering the pivot, is what can reduce the scored
set.

### 8.4 The df cap on judged relevance

The 0.05 df cap was the latency lever from round 2e. Its quality cost was not
measured then, so it was measured now on the full BEIR corpora (nfcorpus
3,633 documents / 323 judged queries; scifact 5,183 / 300), with the fixture
parameters (Porter, k1=0.9, b=0.4, `--hits 1000`), via `beir_eval` and
`python -m eval.cli --metrics ndcg@10`:

| Collection | cap 0.5 (default) | cap 0.05 | delta |
|---|---:|---:|---:|
| nfcorpus | 0.3091 | 0.2940 | -4.9% relative |
| scifact | 0.6712 | 0.6456 | -3.8% relative |

Both exceed the pre-registered 2% relevance gate. **The 0.05 cap should be
rejected on quality grounds**, not merely kept as a latency option. The
combination was also re-measured (round 3h, `BROWS_PRIV_MAX_DF_FRACTION=0.05`):
long 53.1 / 122.5 / 98.4 ms, p95 122.5, essentially identical to stage 2e's
50 / 123 / 98 and its 122.6 p95. The block-aware pivot adds nothing under the
cap either, so the remaining tail there is still plan/score work on the
remaining terms, not the pivot.

### 8.5 Verdict

1. **The pivot is block-aware and exact.** All differentials are green,
   including the 100k randomized engine differential, the 2,000-query segment
   differential and the 200-case server integration test. The first
   implementation was *not* safe; the server differential found it, and the
   block-end sweep is the fix.
2. **The 40 ms gate is not met for long queries.** Long p95 is 322.9-333.3 ms
   (median 324.4) against 338-339 at stage 2. The short class is still under
   40 ms (p95 35.9-38.2).
3. **The true BMW pivot is not a scoring win on this workload.**
   `docs_scored` is unchanged on every query, because the combined block bound
   at each pivot document already exceeds the k=10 threshold. The final code is
   at parity to ~4% faster than stage 2, but that gain is the cached block
   bounds and fewer trait calls, not the block-aware pivot. It should not be
   presented as the lever that closes the long-query gap; keep it for the
   structural form and the case where a tighter bound lands, and do not expect
   it to move `docs_scored` with today's 128-posting block maxima.
4. **What remains and the next lever.** The tail is 61k-196k fully scored
   documents at ~1.6-1.7 us each. The only credible path to 40 ms is to reduce
   that number or the per-document cost, then parallelise:
   - tighter per-block bounds derived from the decoded postings (16-posting
     sub-block maxima or a suffix max within the block): estimate 1.5-2.5x
     fewer scored documents, i.e. 306 -> 120-200 ms at the current per-doc
     cost;
   - a flatter per-document cursor (merge fields into one active block per
     term, cache the contribution) to halve the ~1.7 us/doc: another ~2x;
   - segment-parallel top-k (25 segments over 8 vCPUs, per-segment WAND then
     merge) for an estimated 4-5x, the only single lever with a credible path
     to 40 ms at this scale.
   The 0.05 df cap is not part of that path: it reaches 122 ms p95 at a 3.8-4.9%
   nDCG cost.
5. **The gate is not restated.** It stays 40 ms; the class that misses it is
   named, and the reason is no longer a hypothesis (per-term vs block bounds)
   but a measured property of the bounds relative to the k=10 threshold.

## 9. Stage 4 - segment-parallel top-k with a shared threshold seed

Date: 2026-12-11. Scope: the two remaining levers from 8.5 - tighter per-block
bounds from the decoded postings, and segment-parallel top-k. Result: segment
parallel retrieval is exact, ships, and cuts the long-query class by ~3.2x;
the tighter per-block bounds were implemented, measured, and **reverted** (they
reduce documents scored but not wall time). **The 40 ms gate is still not met
for long natural-language queries**: long p95 is 95.1 / 100.1 / 120.2 ms over
three rounds (median 100.1), against 324.4 ms at stage 3. Short queries stay
well under 40 ms (p95 14.6 / 18.5 / 24.0).

### 9.1 What ships

- `SegmentedSource` (`crates/engine/src/source.rs`): a `PostingsSource` that
  can be split into independent segments. `SegmentIndex::scoped` returns a view
  whose cursors walk one segment while document counts, document frequencies,
  lengths and ids stay collection-wide, so every shard keeps the global IDF and
  the same document ids. Only the cursor walk is scoped; `df` scans still cover
  every segment.
- `retrieve_parallel` (`crates/engine/src/bm25f_retriever.rs`): up to `workers`
  threads pull segment indices from one `AtomicUsize`, run the unchanged
  `retrieve` over a scoped view, and merge each shard's exact top-k with the
  same `TopK` used by the single-source loop. The merge order is
  `(score descending, document id ascending)`, identical to `retrieve`.
- A shared pruning seed: every shard whose top-k fills publishes its k-th score
  in an `AtomicU32`; later shards start their WAND threshold at the highest
  published score instead of `-inf`. That score is reached by k documents of
  the collection, so it is a valid global threshold, and `below_threshold` is
  strict, so a document whose score ties the seed is still scored (ties keep
  the smaller document id).
- Server wiring (`crates/server/src/search.rs`): workers default to
  `std::thread::available_parallelism()`, capped by the segment count.
  `BROWS_PRIV_SEGMENT_WORKERS=off|N` and `BROWS_PRIV_SEGMENT_SEED=off` exist for
  A/B measurements. One worker or one segment takes the original sequential
  path.
- No on-disk format change (`FORMAT_VERSION` is still 3) and **no new
  dependency**: the work is 25 coarse per-request tasks, so `std::thread::scope`
  is cheaper and simpler than adding a work-stealing runtime, and the engine
  keeps no global pool state.

The exactness argument is short: segments cover contiguous, disjoint document
ranges. A document outside its segment's top-k has at least k better documents
in that segment; those are better globally too, so it cannot be in the global
top-k. The seed only skips documents the bounds prove are below a score that k
documents reach. Neither step changes which documents are scored *exactly* or
the order in which contributions are summed.

### 9.2 The tighter bounds that did not earn their place (reverted)

Two versions were built and measured before being reverted:

1. **16-posting window as the cursor block.** Each decoded 128-posting block
   was cut into 16-posting windows, each window's exact `max_tf`/`min_len`
   bound (from the decoded postings and document lengths) became `block_bound`,
   and `block_end` became the window's last document. Documents scored fell
   17-25% (81,553 -> 67,960; 196,023 -> 156,887; 61,264 -> 45,807) but the
   sequential score stage got **worse**: 146.7 / 336.2 / 143.4 ms against
   135 / 306 / 135 at stage 3. The extra block-end events - eight times as many
   pivot events, a `block_end()` refresh per crossing, shorter skips - cost more
   than the 17-25% of scoring it saved.
2. **Suffix maximum inside the 128-posting block.** Window maxima were
   precomputed and turned into a suffix maximum, so `block_bound` shrinks as
   the cursor advances while `block_end` stays the 128-posting boundary (no
   extra events). Documents scored fell 8-11% (74,920 / 180,122 / 54,785), and
   sequential score time was still 152.2 / 320.0 / 145.4 ms - no gain, because
   reading the tighter bound on demand replaced the cached read in the pivot
   and per-advance window updates added the rest.

The estimate in 8.5 (1.5-2.5x fewer scored documents) did not hold for a
structural reason worth recording: the pivot bound at a document is the sum of
the block bounds of the cursors **present at that document**, and those are the
query's high-df terms. On this workload their 16-posting windows are only
1.1-1.3x tighter than their 128-posting blocks, and the k=10 threshold sits
below the sum of several such bounds, so a 1.1-1.3x reduction cannot cross the
skip gate. The measured lever is real but an order of magnitude too small;
both versions are removed from the tree. The reverted experiment is the
evidence that "tighter per-block bounds" is not the remaining gap-closer, and
it keeps the stage-3 cursor untouched.

### 9.3 Correctness evidence

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | pass |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| Workspace tests | `cargo test --workspace` | green (engine 163, server 147, integration suites) |
| Engine differential | `cargo test --release -p browspriv-engine -- --ignored` | 100,000 randomized queries vs exhaustive: 0 mismatches (28.1 s) |
| Segment differential | `cargo test --release -p browspriv-engine --test segment_parity` | 5 passed, including the new parallel test |
| Server parity | `cargo test -p browspriv-server` | 147 + integration green, including `pruned_top_k_matches_exhaustive_ranking_with_and_without_filters` |

The new `parallel_segment_retrieval_matches_the_single_pass` test is the
merge proof in executable form: 300 random queries x workers {2, 3, 8} x seed
{off, on}, with a shared `accept` filter on every case, compares the parallel
result against the single-pass result and requires **bit-identical scores**,
identical document ids, matched fields and contribution lists. The existing
`bounds_dominate_every_posting_and_block` test still walks the cursor contract
the reverted experiments touched.

### 9.4 615k measurement

Protocol identical to 7.6 and 8.3: a fresh server per round, one warmup search
(`cardiology`, not part of the set), then the same 10 sequential distinct
requests against an empty cache (5 short, 3 long natural-language, 2 match
profiles), k=10, no reranker, planner on, Block-Max WAND on, record-sidecar
pages released. Query texts live only in the local `/tmp` script.

| Round | short p50 | short p95 | long p50 | long p95 | search p50 | search p95 |
|---|---:|---:|---:|---:|---:|---:|
| 3m-n-o (stage 3, median) | 22.5 | 36.4 | 159.9 | 324.4 | - | 324.4 |
| 5c (same binary, workers=off) | 22.4 | 40.3 | 159.8 | 342.2 | - | 342.2 |
| 6a (final) | 12.7 | 14.6 | 53.9 | 95.1 | 13.7 | 95.1 |
| 6b (final repeat) | 12.8 | 18.5 | 52.3 | 100.1 | 14.5 | 100.1 |
| 6c (final repeat) | 11.2 | 24.0 | 51.7 | 120.2 | 13.7 | 120.2 |

Percentiles are nearest-rank over the query class (five short, three long), so
the long p95 is the worst long query (long 2) and the short p95 is the worst
short query; `search p50` is over the eight search requests (the two match
profiles are excluded, as in stage 3). The 5c control is the same binary with
`workers=off`; its `docs_scored` is **exactly** stage 3's (81,553 / 196,023 /
61,264), which confirms the reverted bounds left the sequential path untouched
and that the gain in 6a-6c is the parallel driver, not a run difference.

Final `docs_scored` for the three long queries (ranges over 6a-6c):
**104,674-105,781 / 234,489-235,704 / 91,492-94,973**. The p95 query still
scores 234-236k documents, up from 196,023 sequential: the first `workers`
segments of each request start unseeded, so a fraction of the corpus is scored
under a local threshold.

The seed is worth its complexity. Clean A/B on the same binary (5b vs 5a,
`BROWS_PRIV_SEGMENT_SEED=off`):

| Query | docs, no seed | docs, seed | total, no seed | total, seed |
|---|---:|---:|---:|---:|
| long 1 | 124,178 | 106,332 | 67.6 ms | 44.6 ms |
| long 2 | 266,543 | 235,223 | 127.4 ms | 107.1 ms |
| long 3 | 143,726 | 91,530 | 68.2 ms | 49.5 ms |

Stage attribution over the final rounds (ms): score p95 query (long 2)
79.5-90.2, long 1 36.2-37.4, long 3 40.6-43.7; plan 4.0-4.3 / 6.4-6.5 /
5.5; snippet 4.5-4.7 / 4.7-21.2 / 2.2-3.0; total 46.8-47.6 / 94.4-119.5 /
51.0-53.2. `decode_us` in the stage line is the **sum over workers** (45-158 ms
CPU for the long queries); its wall share is roughly one eighth and overlaps
the score stage. The scoring of 235k documents at ~1.7 us each is still 75-90%
of the p95 query's wall time.

Memory and startup are unchanged: RSS idle 2.02 GiB, after the 10 requests
2.17 GiB, peak 2.22 GiB; startup 72-96 s including the df prewarm. The 25
scoped views are pointer copies plus a 26-entry starts vector; the per-worker
state is bounded by the cursors of one segment.

### 9.5 Verdict

1. **The 40 ms gate is not met for long natural-language queries.** They are
   95.1-120.2 ms p95 (median 100.1) at 615k, against 324.4 ms at stage 3. That
   is a 3.2x improvement and still 2.4x above the gate. The short class meets
   it comfortably (p95 14.6-24.0 ms, p50 11.2-12.8).
2. **Segment-parallel top-k and the shared seed earned their place.** They are
   exact (the differentials above), need no new dependency and no format
   change, and account for the whole improvement. The seed alone is a 1.2-1.5x
   cut on the long class (5a vs 5b). Both ship.
3. **Tighter per-block bounds did not earn their place and are reverted.**
   Both the 16-posting-window and the suffix-maximum versions reduced
   `docs_scored` (by 17-25% and 8-11%) but made the sequential score stage
   slower; the pivot's bound is a sum dominated by high-df terms whose windows
   are only 1.1-1.3x tighter than their blocks. The stage-3 cursor is
   unchanged.
4. **What 40 ms would take, in order.** The p95 query's scoring CPU is ~400 ms
   (235k docs at ~1.7 us). The measured parallel speedup is 3.2-3.4x, so 400 ms
   becomes ~120 ms of scoring before imbalance, decode, plan and snippet; the
   observed 95-120 ms total is already at that floor. Reaching 40 ms requires
   the scoring CPU to fall 3x (235k docs at ~0.55 us, or fewer than ~80k
   documents) **and** the serial stages to shrink, because 4 physical cores
   cannot give the 8-10x speedup that parallelism alone would need. The
   remaining credible levers are (a) a per-document cost cut (the flatter
   cursor from 8.5, estimated ~2x), (b) parallel or cached plan/snippet work
   (6.5 + up to 21 ms serial today), (c) an IDF/df floor in the planner, which
   reaches ~122 ms p95 at a 3.8-4.9% judged-nDCG cost and is rejected, and
   (d) restating the target per class. No combination of the two levers tried
   here reaches 40 ms for this class at this scale; the honest statement is the
   one measured above.
5. **Concurrency caveat (follow-up, not measured here).** Each search request
   spawns up to `available_parallelism` scoped threads; the benchmark protocol
   is sequential. Under concurrent HTTP load, requests would oversubscribe the
   CPU, and a shared worker pool (or a request-level admission limit) is the
   next step if concurrent latency matters. The engine keeps no pool state
   today.

