# Serving the full registry at low latency

**Status:** decision proposal, 2026-12-11. This document is analysis only; no code was changed.
**Scope:** the retrieval and scoring path that turns `/api/v1/search` and the search half of `/api/v1/match` into ranked NCT ids at 615,411 studies.
**Measurement base:** `docs/logs/CP-SCALE.md` (the only full-registry serving measurement in the repository) and the 9k index dictionary under `data/indexes/v2` for per-term document frequencies. Every number taken from the 9k dictionary and scaled to 615k is labelled a **projection**, not a measurement.

## 0. Recommendation in five lines

1. Replace the server's per-query posting materialisation with an engine-owned, block-at-a-time BM25F retriever over a `SegmentIndex`, sharing one `PostingsSource` / `TermCursor` abstraction with `InMemoryIndex`.
2. Move the segment reader, posting codec and format constants into `browspriv-engine` (a pure move; segment bytes and the v3 format unchanged) so the engine can implement the segment source without a dependency cycle.
3. Delete `Retriever`, `TermCursor`, `merged_field_postings`, `merged_frequencies` and the synthetic-index phrase matcher from `crates/server/src/search.rs`; keep query planning, filters, explanations, snippets, the query cache and the swap.
4. Compute exact **global** document frequency (union over the 8 fields) once per term and cache it per index version. The segment dictionary stores per-field `doc_freq` only; summing fields changes IDF and breaks served==evaluated parity.
5. Gate the change on a segment-vs-in-memory differential (10k queries in CI, the existing 100k release gate), the existing server and HTTP relevance parity tests, and a measured 615k warm p95 <= 40 ms. If the generic-cursor refactor cannot keep the 100k gate green, fall back to design (b) below with shared scoring functions; do not ship (c).

## 1. What the server does today (the Rescan path)

The served path is not a naive exhaustive scorer: it already implements document-at-a-time WAND with a safe per-term upper bound (`crates/server/src/search.rs:1290`, `:1517`). The problem is what happens **before** WAND: every query term is expanded over every field and every segment, each posting list is decoded in full, and the lists are merged into per-field vectors that live for the whole request.

### 1.1 Call path

- `search_with_options` parses the query and calls `rank_candidates` (`crates/server/src/search.rs:467`, `:769`).
- `rank_candidates` turns every token of every free-text clause into a `TermSpec` over `ALL_FIELDS` (`:51`, `:792`), adds phrase specs and metadata filters, and creates a `Retriever` (`:856-866`).
- `Retriever::add_spec` (`:1411`) loops over the spec's fields, computes `field.term_key(term)` (`crates/indexer/src/fields.rs:107-109`), and calls `merged_field_postings` (`crates/server/src/search.rs:1325`).
- For each of the 25 (or 98) segments, `SegmentReader::postings` binary-searches the dictionary and **decodes the whole posting list** into a fresh `Vec<(u32,u32)>` (`crates/indexer/src/segment_reader.rs:633-665`), then walks every decoded doc id again in `validate_postings` (`:718-740`).
- `merge_postings` (`crates/server/src/search.rs:1342-1370`) merges the segment lists **incrementally**: the first list is moved, then each additional segment allocates `left.len() + right.len()` and copies both lists. With `S` segments each holding `N/S` of a term's postings, the total copied elements is `N * (S+1)/2` (about `13N` at `S=25`, `49.5N` at `S=98`).
- The merged per-field lists are stored in `TermCursor.fields: [Vec<(u32,u32)>; 8]` (`crates/server/src/search.rs:1105`), and every doc id is inserted into a union bitmap to obtain the document frequency (`:1419`, `:1432`).
- `TermCursor::term_upper_bound` makes another full pass over each field list to find its maximum term frequency (`:1290-1316`).
- `Retriever::run` then runs WAND over the materialised cursors (`:1517-1612`), advancing with `partition_point` (`:1144-1151`) and sorting the cursors on every pivot iteration (`:1520-1526`).
- Phrase queries take a second, heavier path: `exact_phrase_matches` (`:1965`) decodes **positions for every phrase term over every segment**, builds `BTreeMap`s, synthesises text for every candidate document, and constructs a fresh `InMemoryIndex` per request (`:1975-2048`). `merged_frequencies` (`:1624`) builds another `BTreeMap` over every posting to compute the phrase IDF.

### 1.2 The segment side has the right data already

`SegmentReader` owns a read-only mmap of the segment file, an owned dictionary (`terms: Vec<TermEntry>`) and owned block metadata (`blocks: Vec<BlockMeta>`, `block_starts: Vec<usize>`) (`crates/indexer/src/segment_reader.rs:204-218`). The v3 block metadata stores, per 128-posting block, `first_doc_id`, `byte_offset`, `max_tf` and `min_doc_len` (`crates/indexer/src/postings.rs:348-363`; format described at `:41-50`). `Bm25::block_max_score` already turns those raw statistics into a query-time Block-Max WAND bound for the single-field case (`crates/engine/src/bm25.rs:164-186`); the BM25F version needs the same formula parameterised by the field's average length and weight. The builder writes these statistics for every field/term from the per-field document lengths (`crates/indexer/src/builder.rs:339`, `crates/indexer/src/postings.rs:503-530`).

So the data needed for block skipping exists on disk today. What does **not** exist is a reader API that exposes a block at a time: `SegmentReader::postings` always decodes the complete list and validates it (`:633-665`), and `block_index` copies every `BlockMeta` into a new `Vec` per call (`:743-753`). That is the adapter gap.

Two structural facts make a fast segment cursor easier than the current code assumes:

1. **Segments hold contiguous, ascending doc-id ranges.** The builder requires dense increasing ids (`crates/indexer/src/builder.rs:226-233`) and flushes pending postings in doc order (`:281-282`, `:327-370`); segment directories are sorted at load (`crates/server/src/state.rs:363-373`). A term's postings across segments are therefore already globally sorted by doc id and disjoint. No k-way merge is needed: a segment cursor is "active segment, then next segment", with whole-segment skipping.
2. **The segment file is validated once at open.** `SegmentReader::open_file` checks magic, version, layout, block offsets and the CRC-32 of the whole file before serving (`crates/indexer/src/segment_reader.rs:240-286`, `:408-468`). The per-query `validate_postings` pass is redundant for correctness; it exists because `postings()` returns a bare vector to callers that cannot see the open-time validation.

### 1.3 Cost arithmetic

Let `N` be the total number of postings a query term has across the 8 fields, and `S` the segment count. Per posting, the current path touches it at least:

| Pass | Touches per posting |
|---|---:|
| varint decode | 1 |
| `validate_postings` doc-id walk | 1 |
| union-bitmap insert (`crates/server/src/search.rs:1419`) | 1 |
| `term_upper_bound` max scan (`:1290`) | 1 |
| incremental merge copies (`:1342`) | `(S+1)/2` |
| **Total at S=25 / S=98** | **17 / 53.5** |

The table is the core of the explanation. The dominant term is not varint decoding; it is the repeated merge copy, which grows linearly with segment count. That is why the measured 98 -> 25 segment change moved p50 from 746 ms to 139 ms (`docs/logs/CP-SCALE.md:219-240`), a 5.4x improvement for a 3.9x segment ratio, not the 6.15x corpus ratio.

#### Per-term posting volume

The 9k demo index (`data/indexes/v2`, 2 segments) gives exact per-field document frequencies. Scaling by `615,411 / 9,000 = 68.38` gives the projection below. The scaling assumes term prevalence is stable between the 9k sample and the full registry; it is a projection, not a measurement of the full index.

| Term | 9k df (all 8 fields) | 615k projected postings | Posting lists touched at 25 / 98 segments |
|---|---:|---:|---:|
| `diabetes` | 2,749 | 187,974 | 200 / 784 |
| `melanoma` | 370 | 25,300 | 200 / 784 |
| `asthma` | 666 | 45,540 | 200 / 784 |
| `heart` | 2,939 | 200,966 | 200 / 784 |
| `failure` | 2,583 | 176,623 | 200 / 784 |
| `breast` | 1,855 | 126,843 | 200 / 784 |
| `cancer` | 5,660 | 387,025 | 200 / 784 |
| `heart failure` (query) | 5,522 | 377,589 | 400 / 1,568 |
| `breast cancer` (query) | 7,515 | 513,868 | 400 / 1,568 |

A projected median query in the CP-SCALE set is therefore a few hundred thousand postings; the short queries range from 25k (`melanoma`) to 514k (`breast cancer`). The three long natural-language queries are not recorded in the log (query text is deliberately not logged; see `docs/privacy.md:24-27`), so their posting volume is unknown; they are almost certainly larger.

#### Explaining 583 ms and 139 ms

Take the median query as ~300k postings across fields:

- At 25 segments: `300k * 17 = 5.1M` posting-touches; measured p50 139 ms implies **~27 ns per touch**.
- At 98 segments: `300k * 53.5 = 16.0M` touches; measured p50 583 ms implies **~36 ns per touch**. Note that 583 ms is the p50 over all ten requests, including the two match requests; the search-only p50 is 746 ms (`docs/logs/CP-SCALE.md:112-121`), which implies ~47 ns/touch. Both are quoted so the range is not an artefact of mixing the two sets.

The same calibration on the cleanest single query, `"breast cancer"` (514k projected postings):

- 25 segments: `514k * 17 = 8.7M` touches; measured 360 ms implies **41 ns/touch**.
- 98 segments: `514k * 53.5 = 27.5M` touches; measured 746 ms implies **27 ns/touch** (the phrase path adds position decoding and a synthetic index, so this is an upper bound on the term-only per-touch cost).

A 27-47 ns per-posting-touch range explains the p50 and the segment scaling within a factor of ~1.7. It does **not** explain every query: at 98 segments `melanoma` measured 583 ms while `diabetes` measured 58 ms (`docs/logs/CP-SCALE.md:124`), although the projection says `melanoma` has ~7.4x fewer postings. CP-SCALE records no stage timings, so this residual cannot be attributed from the data in the repository. The most plausible second term is cold page-fault cost: the index is mmap'd with `MADV_RANDOM` (`crates/indexer/src/segment_reader.rs:313-321`), which disables readahead, and the 98-segment index is 1.5 GiB spread over 98 files (`docs/logs/CP-SCALE.md:84-88`). That hypothesis is **unverified** and is exactly why the plan starts with stage timings. For scale, at 47 ns/touch and 53.5 touches/posting the 2,876 ms max implies ~1.1M postings for that long query; at 27 ns it implies ~2.0M. Both are the range a natural-language query reaches when it contains a few high-df words (`the` alone projects to 1.9M postings), which is why the query planner is part of the plan and not an optimisation afterthought.

The operational memory picture supports the page-cache hypothesis: the server writes a 4.1 GiB decompressed record sidecar at startup (`docs/logs/CP-SCALE.md:104-108`; `crates/server/src/records.rs:12-15`), then maps a 1.5 GiB index. On a 7 GiB WSL host or an 8 GiB instance, the sidecar's page cache competes with the index's posting pages. A query that misses in page cache pays one fault per touched page; `MADV_RANDOM` makes each fault independent. No retrieval code can make cold disk reads free, so the target below distinguishes warm (index resident) from cold (first query after swap).

#### Per-query memory

The merged per-field vectors are 8 bytes per posting and live for the whole request (`crates/server/src/search.rs:1105`). A median 300k-posting query holds ~2.4 MB; `"breast cancer"` ~4.1 MB; a long or stopword-heavy query with 1-3M postings holds 8-24 MB. Because the lists are rebuilt per request, the allocator retains pages: CP-SCALE measured 2.06 GiB idle -> 2.28 GiB after 10 sequential queries (`docs/logs/CP-SCALE.md:104-108`), a +0.22 GiB high-water mark even though only one request runs at a time. With concurrency, the per-request vectors multiply.

### 1.4 A statistic the segment format does not have: global document frequency

The current IDF is computed from the **union of the 8 field posting lists**: `add_spec` inserts every field's doc ids into one `DocBitmap` and counts it (`crates/server/src/search.rs:1419-1438`). The engine's `Bm25f::idf` does the same through `InMemoryIndex::document_frequency`, which counts documents in the combined postings map (`crates/engine/src/bm25f.rs:77-91`; `crates/engine/src/index.rs:288-290`). The parity test pins this exact behaviour (`crates/server/src/search.rs:2477-2532`).

The segment dictionary stores only **per-field** document frequency: the key is `"{field_id}:{term}"` (`crates/indexer/src/fields.rs:107-109`) and `TermEntry.doc_freq` counts documents in that field only (`crates/indexer/src/segment_reader.rs:38-52`, `:617-620`). Summing the 8 field `doc_freq` values overcounts any document that contains the term in more than one field, which changes IDF and therefore every score. Replacing global df with a per-field approximation is a relevance change, not an optimisation, and would break served==evaluated parity.

Any design below must therefore obtain the **exact union** document frequency without re-introducing a full materialisation of every field list. The recommended solution is a per-version, in-memory `DfCache`: on first use of a term, union its 8 field cursors in one streaming pass and store the count; later queries hit the cache. The scan is one pass over `N` postings (no merge copies, no retained vectors), and the cache is bounded and keyed by index version. A build-time global-df sidecar is an alternative, but it adds an index artifact and needs its own compatibility story; the cache keeps the segment format untouched. If measurement shows the first-use scan makes cold p95 miss the target, the sidecar becomes a decision to take explicitly, not a silent format change.

### 1.5 What is not the bottleneck

The 9k-stage profile puts query parsing at 0.007 ms, top-k selection at 0.31 ms and snippet generation at 0.28 ms (`docs/benchmarks/loadtest.md:122-132`). Decode and merge were 12.3 ms for 105k postings, scoring 22.1 ms, and the matched-set build 5.2 ms. The full-registry problem is the same shape, multiplied by 615k documents and 25-98 segments: it is per-posting work, not HTTP, JSON or the heap comparison. Optimising the sort or the snippet path cannot close a 139 ms -> 40 ms gap.

## 2. Three candidate designs

All three share the same performance idea: stop materialising complete posting lists, and read only the blocks a Block-Max WAND actually visits. They differ in where the code lives and how much of the existing engine is reused.

### (a) Trait-based scorer: `PostingsSource` implemented by `InMemoryIndex` and `SegmentIndex`

**Concrete API change.** Add a source abstraction to the engine:

```rust
pub trait PostingsSource {
    type Cursor<'a>: TermCursor where Self: 'a;

    fn doc_count(&self) -> u32;
    /// Exact union document frequency, cached per term.
    fn document_frequency(&self, term: &str) -> u32;
    fn average_field_length(&self, field: u8) -> f32;
    fn field_length(&self, field: u8, doc_id: u32) -> u32;

    /// One cursor per (term, set of fields). The cursor owns no posting
    /// vector: `InMemoryIndex` points at its slices, `SegmentIndex` decodes
    /// one 128-posting block at a time from the mmap.
    fn term_cursor(
        &self,
        term: &str,
        fields: &[u8],
        idf: f32,
        params: Bm25Params,
        weights: &[f32],
    ) -> Self::Cursor<'_>;
}

pub trait TermCursor {
    fn doc_id(&self) -> Option<u32>;
    fn advance(&mut self);
    fn advance_to(&mut self, target: u32);
    fn contribution(&self) -> (f32, bool);       // score, any weighted field
    fn upper_bound(&self) -> f32;                // from block stats, no scan
    fn block_bound(&self) -> f32;                // sum over fields/segments
    fn block_end(&self) -> u32;
    fn explain(&self, out: &mut Vec<TermContribution>);
}
```

`Bm25` and `Bm25f` become generic over `S: PostingsSource` with `S = InMemoryIndex` as the default type parameter, so existing call sites and the offline evaluator compile unchanged; `Wand`, `MaxScore` and `BlockMaxWand` become generic and their internal `TermCursor` is replaced by `S::Cursor`. `Bm25f` additionally gains a `Bm25fWand`/`Bm25fBlockMaxWand` (or a generic `Bm25f` pruning constructor) because the existing engine pruning is single-field BM25 only (`crates/engine/src/pruning.rs:280`, `:384`, `:487`). The BM25F term cursor sums the 8 field contributions at a document and its block bound sums the 8 field block bounds, exactly the logic the server's `TermCursor` implements today (`crates/server/src/search.rs:1105-1316`).

The cursor's global `upper_bound` comes from the term's `BlockMeta` (the maximum `max_tf` and the minimum non-zero `min_doc_len` over the term's blocks, evaluated with the same formula), so the current full-list `term_upper_bound` scan (`crates/server/src/search.rs:1290-1316`) disappears as well.

`SegmentIndex` is a borrowed view, not an owner: `SegmentIndex<'a> { segments: &'a [SegmentReader], field_lengths: &'a [[u32; 8]], field_avgdl: &'a [f32; 8], df_cache: &'a DfCache }`. That avoids a self-referential `AppState`, keeps swap semantics unchanged (the per-request `Arc<AppState>` owns the readers and lengths), and makes constructing one per query a pointer copy. Its cursor uses the contiguous segment ranges: one active segment block, `advance_to` skipping whole segments by doc-id range, and `block_bound` from `BlockMeta::max_tf`/`min_doc_len` via the same formula as `Bm25::block_max_score`, generalised to the field's average length and weight (`crates/engine/src/bm25.rs:164`). A `SegmentReader` needs two small additions: `blocks_for_term(term) -> &[BlockMeta]` (no `to_vec`) and a lazy `decode_block(entry, block) -> Vec<(u32,u32)>`; the current `block_index` copy is at `crates/indexer/src/segment_reader.rs:743-753`.

**Expected latency (projection).** With 25 segments, the index resident, stopword/high-df planning in place and k=10: warm p50 ~10-20 ms, warm p95 ~30-60 ms; first cold query after a swap ~120-300 ms. The CPU component is small: a WAND that visits 20-100k postings at ~20-40 ns each is 0.4-4 ms; the rest is page faults, allocation and the df pass. The target p95 <= 40 ms is plausible for typical queries but **not guaranteed for phrase queries or un-planned long queries**; the verification section makes that explicit.

**Memory effect.** Idle RSS is unchanged (same mmaps) at ~1.65 GiB for the 25-segment index (`docs/logs/CP-SCALE.md:228-230`). Per-query heap falls from O(postings) to O(blocks): each active field/term cursor holds one 128-posting block, so a 10-term query holds tens of KiB instead of megabytes. The df cache is bounded (a few MB for the top terms). The 4.1 GiB record sidecar remains the dominant page-cache competitor; see the operational note in section 6.

**Risk.** Highest of the three. It changes public engine types used by `beir_eval`, `rerank_eval` and the server, and it rewrites the internals of the 100k differential (`crates/engine/src/pruning.rs:717`, `:756`, `:847`). Mitigations: default type parameters keep existing constructors; the trait is introduced behind `InMemoryIndex` first and proven with the existing 5k/100k differential before any segment implementation; the index move (stage 1) is a byte-identical refactor with its own CRC check.

### (b) `SegmentIndex` in the engine with a second constructor

**Concrete API change.** Move `SegmentReader` into the engine (or a small shared segment crate), add `SegmentIndex` that owns `Vec<SegmentReader>` and can borrow the field-length/avgdl tables from the state, and add:

- `Bm25::new_segments(&SegmentIndex, params)` and `Bm25f::new_segments(&SegmentIndex, params, weights)`;
- a new engine `SegmentBm25fRetriever` (or `SegmentBlockMaxWand`) that implements the BM25F document-at-a-time WAND over segment cursors;
- shared free functions `idf()`, `field_contribution()` and `block_max_score()` extracted from `bm25.rs`/`bm25f.rs` so the in-memory and segment paths cannot drift on the formula.

`InMemoryIndex`, `Bm25`, `Bm25f` and the existing pruning retrievers stay as they are. The server deletes its `Retriever` and calls the new engine type. The `PostingsSource` trait is not introduced; the segment path is a parallel implementation that shares the scoring functions, not the iteration code. It still needs the exact global-df provider from section 1.4; the `DfCache` is shared by both designs.

**Expected latency.** If the segment retriever uses the same lazy block cursor and Block-Max WAND as (a), latency is the same within noise: warm p50 ~10-20 ms, warm p95 ~30-60 ms. If it instead reuses `Bm25f::score_term` by materialising `(doc_id, contribution)` vectors, it collapses toward the current cost: p50 ~40-80 ms, p95 ~200-400 ms. The design only earns the projection if the new retriever is cursor-based from the start.

**Memory effect.** Same as (a) for the segment path; the engine gains no per-query full-list vectors. The index move does not change idle RSS. The in-memory reference index used by `beir_eval` is unchanged.

**Risk.** Medium. It avoids destabilising the 100k differential and the `Bm25`/`Bm25f` public API, and it is a smaller diff than (a). The cost is two retrieval implementations (in-memory reference and segment path) and a long-term drift risk: the scoring formula is shared, but the cursor/explanation/filter plumbing is not. That is the audit's debt #4 in a smaller form (`docs/research/AUDIT.md:327-333`).

### (c) Keep the server scorer, add block-max skipping and per-segment term cursors

**Concrete API change.** Only inside `crates/server/src/search.rs` and `crates/indexer/src/segment_reader.rs`:

- replace `TermCursor.fields: [Vec<(u32,u32)>; 8]` with `[SegmentCursor; 8]`, where `SegmentCursor` owns a `SegmentReader` reference, the term key, the current block and the block metadata;
- add `SegmentReader::blocks_for_term` and `decode_block`;
- compute a per-term block bound from `BlockMeta::max_tf`/`min_doc_len` with the server's existing BM25F formula, and use it in the existing WAND pivot logic;
- keep the union bitmap for global df, but fill it incrementally as cursors advance rather than after a full materialisation (or keep a separate df pass);
- replace `exact_phrase_matches`'s synthetic index with a positions cursor (or leave it unchanged initially).

**Expected latency (projection).** The repeated merge copy disappears, which is about 13 of the 17 touches per posting at 25 segments, but the server still decodes every block of every term to build the df bitmap and the upper bound, and the phrase path is unchanged. Warm p50 ~40-80 ms, warm p95 ~200-500 ms; cold is worse. This cannot reach p95 <= 40 ms for the short-query set, and it leaves the second scorer in place.

**Memory effect.** Per-query peak falls because the merged vectors are no longer retained, but the union bitmap and the block buffers still scale with the query; the phrase path still builds a synthetic `InMemoryIndex` per request.

**Risk.** Low code risk, high product risk: the audit's debt #4 remains, the served and evaluated scorers remain separate, and the 40 ms target remains out of reach. It is a reasonable emergency stopgap if (a)/(b) slip, not the destination.

### Comparison

| | (a) Trait-based | (b) Engine `SegmentIndex` | (c) Server block-max |
|---|---|---|---|
| Where retrieval lives | engine, one path | engine, two paths | server |
| Server duplicate deleted | yes | yes | no |
| Uses segment block stats | yes | yes | yes |
| Avoids full posting materialisation | yes | yes (if cursor-based) | partly |
| Exact global df | cache/union scan | cache/union scan | bitmap (full scan) |
| Warm p50 projection | 10-20 ms | 10-20 ms | 40-80 ms |
| Warm p95 projection | 30-60 ms | 30-60 ms | 200-500 ms |
| Idle RSS effect | none | none | none |
| Per-query heap | O(blocks) | O(blocks) | O(bitmap + blocks) |
| Parity risk | medium (refactor) | medium (drift) | high (stays split) |
| Effort | 2-3 weeks | 1.5-2 weeks | 3-5 days |
| Meets p95 40 ms | plausible, must measure | plausible, must measure | no |

## 3. Recommendation

**Choose (a), staged, with (b) as the explicit fallback if the generic-cursor stage cannot keep the 100k differential green.**

Reasoning:

1. **It is the only design that makes the served and evaluated ranking one scoring path with two sources.** The audit's debt #4 is not merely that the server is slow; it is that every relevance number describes `beir_eval` over `InMemoryIndex` while users experience `Retriever` over segments (`docs/research/AUDIT.md:327-330`; `crates/server/tests/http_relevance.rs:1-25`). (a) retires the duplicate; (b) halves it; (c) preserves it.
2. **The segment format already has everything the trait needs.** Block statistics (`max_tf`, `min_doc_len`), per-field dictionary entries, mmap-backed postings and position-aware lists exist (`crates/indexer/src/postings.rs:348-363`, `crates/indexer/src/segment_reader.rs:204-218`). The missing adapter is a cursor API, not new index data. The one exception is global df, which is solved in memory without a format change (section 1.4).
3. **The contiguous doc-range property removes the hardest part of a merged cursor.** Segments partition the dense doc-id space (`crates/indexer/src/builder.rs:226-233`, `:281-282`), so a segment term cursor is a sequential walk with whole-segment skips, not a heap merge. That is why (a) is tractable in 2-3 weeks rather than a rewrite of the pruning engine.
4. **The safety net is unusually strong.** The existing 5k/100k differential (`crates/engine/src/pruning.rs:717`, `:756`, `:847`), the server parity test (`crates/server/src/search.rs:2477`), and the HTTP judged-fixture test (`crates/server/tests/http_relevance.rs:578`, `:609`) can all be run unchanged after each stage. The plan adds a segment-vs-in-memory differential so the new source is held to the same top-k contract.
5. **The projected latency is CPU-capable; the remaining risk is page-cache residency, which no design fixes by itself.** A block-skipping WAND touches ~20-100k postings for a typical k=10 query, i.e. 0.4-4 ms of CPU at 20-40 ns/posting; the 40 ms p95 budget is dominated by page faults and the df pass. The operational plan therefore includes dropping the 4.1 GiB record-sidecar pages after startup and keeping the 25-segment index resident (section 6). If that is not done, p95 will miss regardless of which design ships.

**Why not (b) outright.** (b) is a legitimate 1.5-2 week delivery and is the fallback, but it leaves two retrieval paths and a permanent invitation to drift. The audit already calls the split the highest-leverage architectural problem; shipping a second engine path would codify it. The generic refactor is bounded because the engine has no external dependencies today and its own crate documentation already claims "memory-mapped segment readers" as a responsibility (`crates/engine/src/lib.rs:4-16`).

**Decision trigger for the fallback.** After stage 2 (trait + `InMemoryIndex` + generics), if the 100k differential is not green within one working week, or if the generic signatures force more than a mechanical change at the `beir_eval`/`rerank_eval` call sites, stop and deliver (b): `SegmentIndex` + `SegmentBm25fRetriever` with the shared scoring functions. The server swap and verification are identical either way.

## 4. Ordered implementation plan (file-level)

Each stage is independently green and reversible. No stage changes segment bytes or the v3 format.

### Stage 0 — Instrument the current path and add query planning (2-3 days, parallel)

- **`crates/server/src/search.rs`**: add `Instant` stage timings around (1) term expansion + df, (2) posting decode/merge, (3) WAND scoring, (4) filters, (5) snippet/result assembly. Do not record query text (`docs/privacy.md:24-27`); emit aggregate histograms only.
- **`crates/server/src/metrics.rs`**: add the stage histograms and a per-query postings-touched counter.
- **`crates/server/src/search.rs:769-877`**: before retrieval, drop query tokens that are English stopwords (`browspriv_engine::analysis::is_stopword`, `crates/engine/src/analysis.rs:75`) and cap terms whose union df exceeds a configurable fraction of the collection. This is the only cheap way to stop `the`/`of`/`and` (projected 1.6-2.4M postings each; section 1.3) from dominating long queries. Measure nDCG on the judged fixture before enabling the cap, and apply the same planner in the offline evaluator: changing only the served path breaks the parity gate (`crates/server/tests/http_relevance.rs:1-25`).
- **`crates/server/src/records.rs`**: after the indexed sidecar is finalised, advise the kernel to drop its pages (`posix_fadvise(POSIX_FADV_DONTNEED)` on the sidecar range) so the index retains page cache on an 8 GiB host. This is an operational change; it must not change record contents or the `Indexed`/`Stream` contract (`crates/server/src/records.rs:12-22`).
- **Exit:** the CP-SCALE query set reports which stage dominates at 615k; the long-query posting count is known without logging the query.

### Stage 1 — Move the segment reader, codec and format constants into the engine (2-3 days)

- **`crates/engine/Cargo.toml`**: add `memmap2 = "=0.9.12"` (the version already pinned by the indexer).
- **Move** `crates/indexer/src/postings.rs` -> `crates/engine/src/postings.rs`; `crates/indexer/src/segment_reader.rs` -> `crates/engine/src/segment_reader.rs`; the format constants and validation helpers from `crates/indexer/src/segment.rs` -> `crates/engine/src/segment.rs`. Keep `SegmentWriter`, the builder and the attribute columns in the indexer.
- **`crates/indexer/src/lib.rs`**: replace the moved `pub mod` declarations with re-exports of the engine modules, keeping a thin local `segment` shim that re-exports the format constants and hosts `SegmentWriter`, so existing indexer/server paths compile.
- **`crates/indexer/src/{builder,segment,attributes}.rs`**: update imports to the engine re-exports. No logic change.
- **`crates/engine/src/lib.rs`**: declare the modules and update the "Implemented so far" list (`crates/engine/src/lib.rs:18-25`) to include the segment reader.
- **Exit:** `cargo test -p browspriv-engine -p browspriv-indexer` green; build a fixture index with the pre-move and post-move binaries and compare every `segment.bpvs` SHA-256 and the manifest CRCs. `crates/indexer/tests/segment_format.rs` and `crates/indexer/tests/index_build.rs` are the format contract.

### Stage 2 — `PostingsSource`, `InMemoryIndex` implementation, generic scorers (4-6 days)

- **`crates/engine/src/source.rs`** (new): `PostingsSource`, `TermCursor`, `TermContribution`, `DfCache` (bounded, version-scoped, exact union; see section 1.4).
- **`crates/engine/src/index.rs`**: implement `PostingsSource` for `InMemoryIndex` (cursor over the existing `&[Posting]` slices; `document_frequency` from `postings`; field lengths from `field_lengths`).
- **`crates/engine/src/scoring.rs`** (new, optional but recommended): move `idf`, `field_contribution` and `block_max_score` here so `bm25.rs`, `bm25f.rs` and the segment cursor share one formula.
- **`crates/engine/src/bm25.rs`**: `Bm25<'a, S: PostingsSource = InMemoryIndex>`; `new` remains `Bm25<'a, InMemoryIndex>`; add `with_source`. Rewrite `score_term`/`search` over cursors, preserving query-term summation order and doc-id tie-break (`crates/engine/src/bm25.rs:103-180`, `:254-280`).
- **`crates/engine/src/bm25f.rs`**: `Bm25f<'a, S: PostingsSource = InMemoryIndex>`; rewrite `score_term`/`search` over the 8-field cursor; keep the `idf` formula identical (`crates/engine/src/bm25f.rs:77-91`).
- **`crates/engine/src/pruning.rs`**: make `TermCursor` hold `S::Cursor` and compute `upper_bound`/`block_bound` from the cursor; `Wand`, `MaxScore`, `BlockMaxWand` generic with default source. Keep `PruningStats` semantics (`:75-88`).
- **`crates/engine/src/bin` consumers**: `beir_eval`/`rerank_eval` need no call-site change if the default type parameter works; if not, add a type alias.
- **Exit:** `cargo test -p browspriv-engine` green, including `random_cases_match_the_exhaustive_scorer` (5k) and `edge_cases_match_the_exhaustive_scorer`; `cargo test --release -p browspriv-engine -- --ignored` green (100k). This is the fallback decision point.

### Stage 3 — `SegmentIndex`, block cursor, exact df cache (4-6 days)

- **`crates/engine/src/segment_index.rs`** (new): `SegmentIndex<'a>` over `&'a [SegmentReader]`, `&'a [[u32; FIELD_COUNT]]`, `&'a [f32; FIELD_COUNT]`, `&'a DfCache`; compute each segment's doc-id range by prefix-summing `doc_count` in directory order; expose `doc_count`, `average_field_length`, `field_length`, `document_frequency` (cache miss -> union cursor pass).
- **`crates/engine/src/segment_cursor.rs`** (new): `SegmentTermCursor` with one active field/segment block; `advance_to` skips whole segments by range and blocks by `first_doc_id`; `decode_block` on demand (at a block offset the first stored varint is the delta from the previous block; the decoder takes the document id from `BlockMeta::first_doc_id` and continues from there, so blocks are independently addressable); `block_bound` = sum over fields of `block_max_score(idf, max_tf, min_doc_len, field_avgdl, field_weight)`; `explain` emits the same `TermContribution` fields as the server's `TermExplanation` (`crates/server/src/search.rs:109-125`).
- **`crates/engine/src/segment_reader.rs`**: add `blocks_for_term(&self, term) -> &[BlockMeta]` (slice, no `to_vec`) and `decode_block(&self, entry: &TermEntry, block_index: usize) -> Result<Vec<(u32,u32)>, SegmentError>`. Keep `postings()` for tests and compatibility.
- **`crates/engine/src/source.rs`**: `impl PostingsSource for SegmentIndex`.
- **Exit:** unit tests assert the cursor yields the same `(doc,tf)` stream as `SegmentReader::postings` on a fixture; `advance_to` skips correctly across segment and block boundaries; every `block_bound` is >= the actual contribution of every posting in its block (property test, 10k random blocks).

### Stage 4 — Segment differential, phrase cursor, filters (3-5 days)

- **`crates/engine/tests/segment_parity.rs`** (new): build the same corpus into an `InMemoryIndex` and into a temporary on-disk index; run 10k random queries (k=1,5,10,50), including repeated terms, negations, phrases and field filters; assert identical top-k ids and scores within `1e-6` against `Bm25f`. Add an ignored 100k release variant.
- **`crates/engine/src/segment_cursor.rs`**: phrase cursor over `postings_with_positions` (`crates/indexer/src/segment_reader.rs:671-700`), replacing `exact_phrase_matches`'s synthetic index (`crates/server/src/search.rs:1965-2048`). Preserve the `occurrences * sum(idf)` score (`crates/engine/src/bm25.rs:188-205`).
- **`crates/engine/src/pruning.rs`**: add a filter predicate to the retrievers (`accept: &dyn Fn(u32) -> bool`) applied **before** `TopK::offer`, preserving the server's pre-filter semantics and threshold behaviour (`crates/server/src/search.rs:438-442`, `:845-856`). Post-filter mode stays in the server: rank a larger pool, then filter.
- **Exit:** 5k/100k differential green over both sources; phrase property tests green; `http_relevance` still green after the server swap in stage 5.

### Stage 5 — Swap the server onto the engine retriever (3-5 days)

- **`crates/server/src/state.rs`**: keep `segments: Vec<SegmentReader>` (`:166`), `field_lengths` (`:175`) and `field_avgdl` (`:177`); add a `DfCache` field (per index version). Do not store a self-referential `SegmentIndex`; construct `SegmentIndex::new(&state.segments, &state.field_lengths, &state.field_avgdl, &state.df_cache)` at the start of a request.
- **`crates/server/src/search.rs`**: delete `Retriever` (`:1372-1612`), `TermCursor` (`:1082-1316`), `merged_field_postings` (`:1325`), `merge_postings` (`:1342`), `merged_frequencies` (`:1624`), `DocBitmap` (`:1019-1077`, unless still needed for required/negated sets) and `exact_phrase_matches` (`:1965`). Rewrite `rank_candidates` (`:769-877`) to build a query plan (terms, fields, weights, required/negated, filters, phrases) and call the engine retriever once per clause set.
- **Explanations**: have the engine retriever emit `Vec<TermContribution>` for accepted documents only, matching the current `TermExplanation` contract (`crates/server/src/search.rs:109-125`, `:974-987`); the server maps it into `SearchResult.explanation`.
- **`crates/server/src/routes.rs`**: move `search`/`match` CPU work into `tokio::task::spawn_blocking` with a bounded pool; the audit's latency and worker-blocking note (`docs/research/AUDIT.md:327-333`). The `Arc<AppState>` snapshot is cloned before the blocking call, preserving swap semantics (`crates/server/src/swap.rs:139-145`).
- **`crates/server/src/bin/filter_bench.rs`, `weight_bench.rs`**: keep `rank`, `rank_with_pool`, `rank_with_ranking` signatures; they are benchmark consumers (`crates/server/src/bin/filter_bench.rs:19`, `crates/server/src/bin/weight_bench.rs:15`).
- **Exit:** `cargo test -p browspriv-server` green, including `ranking_matches_the_engine_bm25f_reference` (`crates/server/src/search.rs:2477`) and both `http_relevance` tests (`crates/server/tests/http_relevance.rs:578`, `:609`).

### Stage 6 — Measure at 615k and tune (2-3 days)

- Rebuild the full registry with the default 8M posting budget (25 segments; `crates/indexer/src/bin/build_index.rs:37`).
- Run the CP-SCALE query set (5 short, 3 long natural-language, 2 match) in a fresh server, cold and warm; report p50/p95/p99/max, RSS, PSS and file-backed pages.
- If warm p95 misses 40 ms, in order: (1) prewarm the df cache for the top-N terms by dictionary df at startup; (2) raise the posting budget to 16M (~16 segments; build peak ~1.5 GiB by extrapolation, must be measured); (3) add an offline segment-compaction pass (25 -> 4-8 segments; no format change); (4) revisit the df sidecar. Do not lower the target.

## 5. Verification: what would prove it

### Correctness gates (must all pass before the server swap)

| Gate | Command | Pass condition |
|---|---|---|
| Engine differential, in-memory | `cargo test -p browspriv-engine` | 5k randomized queries, zero top-k/score mismatches (`crates/engine/src/pruning.rs:839-842`) |
| Engine differential, full | `cargo test --release -p browspriv-engine -- --ignored` | 100k queries, zero mismatches (`crates/engine/src/pruning.rs:847`) |
| Segment differential | new `cargo test -p browspriv-engine --test segment_parity` | 10k queries, InMemoryIndex vs on-disk SegmentIndex, identical top-k within `1e-6` |
| Segment differential, full | new ignored release test | 100k queries, same condition |
| Server parity | `cargo test -p browspriv-server ranking_matches_the_engine_bm25f_reference` | same order and scores within `1e-5` (`crates/server/src/search.rs:2477-2532`) |
| HTTP relevance | `cargo test -p browspriv-server --test http_relevance` | judged fixture top-10 matches the offline evaluator (`crates/server/tests/http_relevance.rs:578`, `:609`) |
| Index bytes | build a fixture before/after stage 1; compare SHA-256 and manifest CRC | byte-identical segment files |
| Workspace | `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check` | green (`Makefile:11-29`) |

### Latency gate at 615k

Protocol: full registry (615,411 studies), 25-segment index (1.15 GiB), fresh server, 8 GiB host, record sidecar pages dropped after startup, no reranker, k=10, query cache cleared before each round.

| Metric | Target | Notes |
|---|---:|---|
| Warm p50 search | <= 10 ms | PRD Tier 1 target (`docs/PRD.md:205`) |
| Warm p95 search | <= 40 ms | the gate (`docs/checkpoints.md:57`) |
| Cold p95 (first query after swap) | <= 250 ms | operational target, not in the PRD; covers page faults and the df pass |
| p99 / max | reported, no gate | long-tail visibility |
| Idle RSS | <= 1.8 GiB | 25-segment baseline is 1.65 GiB (`docs/logs/CP-SCALE.md:228-230`) |
| RSS after 10 queries | <= 1.9 GiB, no monotonic growth over 1k queries | catches per-request leaks |
| PSS and file-backed pages | reported separately | the 2.06 GiB RSS is mostly file-backed index pages |

The gate is **warm** by design: if the 1.15 GiB index is not resident, cold page faults dominate and no retrieval design can promise 40 ms. Report cold separately; do not average it into the warm number.

### Falsifiers

The recommendation is wrong if any of these happens:

- The segment differential finds any top-k mismatch that is not a test bug. Stop; the cursor or the df cache is wrong.
- Warm p95 remains above 40 ms after the query planner, the df cache and the 25-segment index are in place. Then the tail is structural (phrase positions or page faults); publish the measured number and move to (b)/compaction, not a larger claim.
- Idle RSS grows above 2.0 GiB, or per-query RSS does not return to baseline. The df cache or the cursor buffers are retaining too much.
- `http_relevance` changes the top-10. The rewrite changed scoring; fix it before any latency work continues.

## 6. What must NOT change

### 6.1 Served == evaluated parity

- The server and the offline evaluator must keep producing the same ranking and scores. The current contracts are the engine differential (`crates/engine/src/pruning.rs:717-848`), the server's `Bm25f` reference test (`crates/server/src/search.rs:2477-2532`) and the HTTP judged-fixture test (`crates/server/tests/http_relevance.rs:1-25`, `:578`, `:609`). The audit's debt #4 exists precisely because these were different code (`docs/research/AUDIT.md:327-333`); the replacement must not create a third path.
- Preserve the exact scoring details: Lucene IDF `ln(1 + (N - df + 0.5)/(df + 0.5))` (`crates/server/src/search.rs:1614-1621`; `crates/engine/src/bm25f.rs:77-91`), `k1=1.2`, `b=0.75` (`crates/server/src/search.rs:45-48`), field weights (`crates/server/src/ranking.rs:108-115`), query-term summation order and doc-id tie-break (`crates/server/src/search.rs:903-916`, `:1560-1608`). A block bound may be conservative; a score may not change.
- Keep explanation contributions summing to the returned score (`crates/server/src/search.rs:2102` test) and keep phrases scored as `occurrences * sum(idf)` (`crates/engine/src/bm25.rs:188-205`).

### 6.2 The index format

- The segment format is v3: magic, version, header flags, dictionary/postings/block-meta/footer layout, CRC-32 (`crates/indexer/src/segment.rs:62-92`; `crates/indexer/src/segment_reader.rs:264-320`). Keep `FORMAT_VERSION = 3` (`crates/indexer/src/segment.rs:68`) and v2 read compatibility (`crates/indexer/src/segment_reader.rs:34-40`, `:539-566`).
- The move in stage 1 is a pure code move. Prove it by rebuilding a fixture index and comparing every segment file byte-for-byte and the manifest CRC. Do not add required fields, change block size (`POSTINGS_PER_BLOCK = 128`, `crates/indexer/src/postings.rs:59`), or alter the term-key namespace (`crates/indexer/src/fields.rs:107-109`).
- The global-df cache is in memory and per index version. It is not a new on-disk format. If a sidecar is later chosen, it must be optional, versioned in the manifest, and ignored by readers that do not know it; that is a separate decision with its own compatibility test, not a silent format change.

### 6.3 Swap semantics

- Keep the active generation behind `RwLock<Arc<AppState>>`; a request clones the `Arc` once and holds it for its lifetime (`crates/server/src/swap.rs:1-18`, `:94`, `:139-145`).
- A reload fully loads and validates the new state before taking the write lock; any error leaves the old generation serving (`crates/server/src/swap.rs:175-216`). The old generation stays mapped until its last `Arc` drops (`:250-261`). A borrowed `SegmentIndex` built from the request's `Arc<AppState>` preserves this; do not introduce a global index pointer that outlives the generation.
- The query cache stays inside `AppState` and is keyed by index version, normalized query and `k`; a swap installs an empty cache (`crates/server/src/swap.rs:15-18`, `:350-366`; `crates/server/src/state.rs:196`, `:490-505`).
- Rollback remains "repoint the pointer and reload", not an in-place rewrite.

### 6.4 Privacy

- Query text and profile text are never logged, cached on disk, or written to any file (`docs/privacy.md:9-17`, `:24-27`, `:45-46`). New stage timings and counters must be aggregate-only; the `DfCache` holds public index terms, is in memory, bounded and version-scoped, and must never be logged or persisted.
- No profile data enters the retrieval path. The filter predicate sees `AttributeFilter` over public trial attributes (`crates/server/src/search.rs:349-395`), not the patient profile; the profile is used only by the eligibility matcher after retrieval.
- Keep the match audit line count-only (`docs/privacy.md:18-20`) and the `Debug` redaction (`docs/privacy.md:13-16`).
- The record sidecar holds only public registry JSON (`crates/server/src/records.rs:1-22`; `docs/privacy.md:56`); do not add user content to it.

### 6.5 Records and result assembly

- Keep the record backend contract: `Indexed` O(1) positioned reads over a temporary decompressed sidecar, `Stream` as the no-disk fallback (`crates/server/src/records.rs:1-22`, `:46-50`, `:323`). Retrieval must not read records; snippets read them only for accepted top-k documents (`crates/server/src/search.rs:1838-1850`).
- Keep the pre/post filter modes and the larger post-filter pool (`POST_FILTER_POOL = 1000`, `crates/server/src/search.rs:407`, `:845-856`). Pre-filter is measured faster and is the default; do not silently swap them.
- Keep result ordering and the cache's byte-bounded eviction (`crates/server/src/state.rs:196`, `:490-505`; `crates/server/src/swap.rs:350-366`).

## 7. Risks, open questions and what is not verified

1. **Cold page-fault cost is not decomposed.** CP-SCALE has no stage timings, and the per-query spread at 98 segments (melanoma 583 ms vs diabetes 58 ms) is not explained by projected posting volume. Stage 0 instrumentation is a prerequisite, not a nicety.
2. **The 9k -> 615k df scaling is a projection.** The 9k sample may not be representative for every term; the full-index df is unknown because the full index was deleted after CP-SCALE (`docs/logs/CP-SCALE.md:265-285`). The cost-model conclusions are robust to a 2x df error; the exact latency projection is not.
3. **The 40 ms p95 target may not be reachable for every query class.** The projection is 30-60 ms warm for typical queries. Phrase queries and un-planned long queries are the tail risks. The plan treats 40 ms as a gate to measure, not a claim; if it misses, the document says so and lists the next levers.
4. **The record sidecar competes for page cache.** 4.1 GiB of sidecar plus a 1.15 GiB index on an 8 GiB host is tight. Dropping the sidecar pages after startup is the cheapest mitigation; verify it does not slow trial detail (`crates/server/src/records.rs:12-15`).
5. **Moving the reader into the engine changes crate ownership.** The engine has no dependencies today; adding `memmap2` and the segment modules is a deliberate ownership change. The alternative, a new `browspriv-segment` crate, avoids growing the engine but adds a crate and re-export churn. Either is acceptable; the plan chooses the engine because its crate docs already claim segment readers (`crates/engine/src/lib.rs:4-16`).
6. **No measurement was taken for this document.** All 615k statements are from CP-SCALE; all per-term counts are projections from the 9k dictionary; all latency numbers for the candidate designs are projections and are labelled as such. The verification section is the instrument that would replace them with measurements.

## Appendix A: reproducing the projections

The per-term document frequencies in section 1.3 were read from the 9k demo index dictionary (`data/indexes/v2/segments/seg-000000`, `seg-000001`; format: `crates/indexer/src/segment_reader.rs:38-52`). The scaling factor is `615,411 / 9,000 = 68.379`. The merge-copy factor is `(S+1)/2` from the incremental merge in `crates/server/src/search.rs:1342-1370`. The per-touch time is calibrated from the measured 25-segment and 98-segment CP-SCALE latencies (`docs/logs/CP-SCALE.md:118-124`, `:233-234`) and is reported as a 27-47 ns range, not a hardware benchmark.

## Appendix B: the one-line version

The server currently pays ~17 (25 segments) to ~54 (98 segments) touches per posting to decode, validate, union, bound and merge every query term, and it pays it again for every request; the engine already has the block statistics and the pruning algorithms to read only the blocks a top-k query needs. Move the reader into the engine, give `InMemoryIndex` and `SegmentIndex` one cursor trait, delete the server's `Retriever`, and measure the 615k warm p95 against 40 ms.
