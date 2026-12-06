# CP8b log - Block-Max WAND

Status: Block-Max WAND is implemented end to end. The segment block index now
stores real per-block statistics, the engine has a `BlockMaxWand` retriever
that is differentially exact against the exhaustive scorer, and it prunes at
least as well as WAND on the randomized suite and in aggregate on the trial
corpus. The comparison table is recorded below.

## Delivered

- `crates/indexer/src/postings.rs`: `BlockMeta` is now
  `{ first_doc_id, byte_offset, max_tf, min_doc_len }`; `encode_blocks_with_lengths`
  and `encode_blocks_with_positions_and_lengths` compute the per-block extremes
  in the same pass as the encoded bytes (the old length-less functions remain
  as wrappers that record an unknown length).
- `crates/indexer/src/segment.rs`: segment format v3, `BLOCK_META_SIZE = 20`,
  `SegmentWriter::add_term_with_lengths` and
  `add_term_with_positions_and_lengths`.
- `crates/indexer/src/segment_reader.rs`: accepts v2 and v3 files; v2 block
  entries report their statistics as unknown.
- `crates/indexer/src/builder.rs`: the flush passes each field's document
  lengths (already tracked for BM25F statistics) to the writer.
- `crates/engine/src/pruning.rs`: `BlockMaxWand`, a 128-posting block index on
  every term cursor, and the block-max pivot check.
- `crates/engine/src/bm25.rs`: `Bm25::block_max_score`, which turns the stored
  statistics into an impact bound with the scoring formula.
- `crates/engine/examples/pruning_bench.rs`: the measurement harness.

## Decisions

**Raw statistics, not a precomputed max score.** A max score depends on
query-time parameters (`k1`, `b`, the IDF and the average field length), so the
index stores what is parameter-free: the block's largest tf and smallest
document length. A reader evaluates

```
block_max = idf * tf_max * (k1 + 1)
                  / (tf_max + k1 * (1 - b + b * min_doc_len / avgdl))
```

which is the engine's own BM25 contribution formula (`Bm25::block_max_score`),
so the bound and the score cannot drift apart.

**Min doc length, not max.** The contribution grows with tf and shrinks as the
length normalization grows; the normalization grows with the document length.
The maximum over a block is therefore bounded by evaluating at the largest tf
and the *smallest* length. A maximum length would under-estimate the block and
could prune a real hit. Proof sketch: for every posting in the block,
`tf <= tf_max` and `K(dl) >= K(dl_min)` (for `b >= 0`), and
`tf / (tf + K)` is increasing in tf and decreasing in K.

**Format v3, with v2 still readable.** The block entry grew from 16 to 20
bytes, so the layout changed and the version had to. The reader accepts both
v2 and v3: `data/indexes/v2` is a v2 sample index and keeps loading (its block
entries simply carry no statistics); a v2-era reader would misparse a v3 file,
which is exactly what the version check is for. The writer only writes v3.

**In-memory BMW.** `InMemoryIndex` is the engine's reference index: it does
not read segment files, so BMW builds its own block index from each term's
materialized contributions, using the same 128-posting block size as the
segment format. Its block maxima are exact, which is the tightest bound this
representation allows. A segment-backed retriever would use
`Bm25::block_max_score` over `BlockMeta` instead; the formula and the
statistics are shared, the source of the postings is not.

**Tight pivot bound.** For the pivot document itself only cursors positioned at
it can contribute (a cursor past it does not contain it, posting lists are
sorted), so the pivot bound sums just their block maxima. The range jump is
more conservative: it also charges the term bounds of later cursors, because a
document skipped together with the pivot may still be inside their posting
lists. Cursors jump to just past the *earliest* block boundary among them, so
every skipped cursor is still inside the block whose maximum justified the
jump.

## Verification

`cargo test -p browspriv-engine -p browspriv-indexer`:

| suite | tests |
| --- | ---: |
| engine unit | 90 |
| indexer unit | 34 |
| index_build | 9 |
| segment_format | 17 |
| **total** | **150** |

The 200-case randomized differential test now runs all four strategies on the
same random corpora and queries (50-500 documents, Zipf-ish 30-term vocabulary,
1-8 query term occurrences, k in {1, 5, 10, 50}). Every case asserts the same
top-k as the exhaustive scorer: same document IDs, same order, scores within
`1e-6`. Over the 200 cases:

| strategy | docs scored |
| --- | ---: |
| WAND | 23335 |
| MaxScore | 24655 |
| BMW | 22584 |

BMW scores 751 fewer documents than WAND (3.2% less), asserted as
`bmw_total <= wand_total`.

`cargo fmt --all --check` and
`cargo clippy -p browspriv-engine -p browspriv-indexer --all-targets -- -D warnings`
are clean.

## Pruning comparison on the trial index

Setup: the 9000-trial corpus from `data/parsed/v1/docs.jsonl.zst`. The sample
index `data/indexes/v2` was built from exactly that store
(`index.manifest.txt` records `store=data/parsed/v1`, `doc_count=9000`); the
engine's reference index is in-memory and cannot read segment files, so the
benchmark rebuilds it from the same documents. Searchable text per trial:
brief title, summary, eligibility text and conditions (the same fields as
`trial_search`), 2,833,130 tokens, average length 314.79. `k = 10`,
`Bm25Params::default()` (`k1 = 1.2`, `b = 0.75`), release build, WSL2 Ubuntu.
1000 runs per cell after 5 warm-up runs; p50/p95 are nearest-rank over the
runs. Command:
`cargo run --release -p browspriv-engine --example pruning_bench -- /tmp/cp8b_corpus.tsv 1000`.

| query | strategy | docs scored | p50 (us) | p95 (us) |
|---|---|---:|---:|---:|
| cancer | exhaustive | 2050 | 296.3 | 630.6 |
| cancer | WAND | 2050 | 169.2 | 433.2 |
| cancer | MaxScore | 62 | 159.7 | 411.1 |
| cancer | BMW | 1408 | 166.2 | 429.1 |
| diabetes | exhaustive | 1345 | 200.6 | 452.8 |
| diabetes | WAND | 1345 | 175.4 | 520.2 |
| diabetes | MaxScore | 51 | 178.6 | 457.7 |
| diabetes | BMW | 1280 | 193.8 | 477.1 |
| breast cancer | exhaustive | 2233 | 606.9 | 1651.6 |
| breast cancer | WAND | 453 | 323.8 | 869.0 |
| breast cancer | MaxScore | 134 | 355.1 | 1161.7 |
| breast cancer | BMW | 453 | 318.1 | 992.3 |
| asthma | exhaustive | 353 | 61.8 | 144.5 |
| asthma | WAND | 353 | 37.4 | 66.6 |
| asthma | MaxScore | 45 | 39.2 | 77.0 |
| asthma | BMW | 353 | 41.7 | 76.1 |

Totals over the four queries: exhaustive 5981 docs scored, WAND 4201,
MaxScore 292, BMW 3494. BMW prunes 17% of WAND's scored documents.

Reading:

- BMW is exact on every query (the harness asserts the full top-k against the
  exhaustive scorer) and never scores more documents than WAND; it scores
  fewer on `cancer` (1408 vs 2050) and `diabetes` (1280 vs 1345) and ties on
  `breast cancer` and `asthma`, where the block maximum of the pivot's block
  stays above the k-th score.
- MaxScore scores far fewer documents than either: it evaluates exact partial
  scores per candidate, which is finer-grained than a block-level bound. The
  in-memory reference index materializes every contribution, so it can do
  that; the block bound is what a compressed segment can offer.
- Wall time is noisy in WSL2 (p95 swings by 2x between invocations on a shared
  machine), so treat it as indicative: BMW is about 1.8x faster than
  exhaustive on `cancer` and 1.9x on `breast cancer` at the p50, and roughly
  level with WAND. Pruning costs (block bookkeeping) offset the scoring saved
  when the corpus is small; the deterministic `docs scored` column is the
  reliable comparison.

## Follow-ups

- `data/indexes/v2` predates the block statistics (it is a v2 file). It still
  loads; rebuilding it with `build_index --store data/parsed/v1 --out
  data/indexes/v2` would write v3 segments whose block entries carry real
  `max tf` / `min doc length`. Not done here because it overwrites the
  existing sample index.
- The server's search path indexes the parsed store in memory, like this
  measurement; wiring a segment-backed BMW is what would consume the on-disk
  statistics at query time.
