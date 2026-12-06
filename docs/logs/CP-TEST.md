# CP-TEST - Rust test hardening (crates/**)

- Date: 2026-12-06
- Scope: `crates/**` (engine, indexer, server, eligibility, tools) and this file.
  `python/` and `web/` were not touched.
- Environment: /root/projects/trialscope (WSL2 Ubuntu), rustc/cargo 1.100.1.
- Repo gate: `.codegraph` = False (no CodeGraph index; normal search used).
- No external crates were added: every random generator is the repo's own
  std-only LCG (MMIX constants).

## Baseline (before)

Measured with `cargo test --workspace` on the untouched tree. The brief and
docs/logs/FINAL-VERIFICATION.md say 277 tests; the tree now measures **285**
(the server library grew since that report was written), so 285 is the baseline
used below.

| Crate | Tests | Breakdown |
| --- | --- | --- |
| browspriv-eligibility | 30 | lib 23, metamorphic 5, wording 2 |
| browspriv-engine | 90 | lib 90 |
| browspriv-indexer | 74 | lib 48, index_build 9, segment_format 17 |
| browspriv-server | 79 | lib 76, http_fuzz 1, startup_corruption 2 |
| browspriv-tools | 12 | loadgen 7, rerank_eval 5 |
| doc-tests | 0 | none |
| **Total** | **285** | |

## After

| Crate | Tests | Breakdown | Delta |
| --- | --- | --- | --- |
| browspriv-eligibility | 33 | lib 23, metamorphic 5, properties 3, wording 2 | +3 |
| browspriv-engine | 92 | lib 91 + 1 ignored (100k gate) | +2 |
| browspriv-indexer | 76 | lib 49, index_build 9, segment_format 18 | +2 |
| browspriv-server | 86 | lib 82, http_fuzz 1, startup_corruption 3 | +7 |
| browspriv-tools | 12 | loadgen 7, rerank_eval 5 | 0 |
| doc-tests | 16 | engine 6, indexer 5, eligibility 5 | +16 |
| **Total** | **315** | 314 run + 1 ignored | **+30** |

## What was added

1. **100,000-query differential** (`crates/engine/src/pruning.rs`).
   `run_differential` builds 8 random corpora once from a fixed-seed LCG and
   runs shared queries against the exhaustive scorer, WAND, `MaxScore` and
   Block-Max WAND, asserting identical doc ids, order, scores (1e-6) and that
   each strategy never scores more documents than exhaustive. Assertions are
   batched: the first 10 mismatches are formatted only on failure.
   - `random_cases_match_the_exhaustive_scorer`: 5,000 queries, runs in the
     normal suite (replaces the old 200-case loop).
   - `hundred_thousand_queries_match_the_exhaustive_scorer`: the pre-registered
     gate, `#[ignore]`d. Run with
     `cargo test --release -p browspriv-engine -- --ignored`.
   - `crates/server/src/search.rs`:
     `pruned_top_k_matches_exhaustive_ranking_with_and_without_filters` adds
     200 randomized cases over the 200-trial corpus, with no attribute filter,
     status/phase filters in `FilterMode::Pre` and an age filter in
     `FilterMode::Post`, always comparing against the corpus-sized-k
     exhaustive ranking.
2. **Property tests** (std-only LCG style):
   - `crates/indexer/tests/segment_format.rs`: the 100-case segment fuzz now
     also checks term order, doc frequency and block index for every term, and
     requires every sampled bit flip (10 per segment) and every truncation
     (0, 1/4, 1/2, len-1) of every random segment to be rejected.
   - `crates/engine/src/query.rs`: `ast_round_trips_through_text` - 2,000
     representable ASTs rendered to text and reparsed must be identical.
   - `crates/indexer/src/attributes.rs`: `random_rows_round_trip_with_sentinels`
     - 500 random registry records through `AttributesBuilder`/`Attributes`,
     including `AGE_ABSENT`, unknown sex/status, empty phase and the day-0 /
     enrollment-0 "absent" sentinels.
   - `crates/eligibility/tests/properties.rs`: a satisfied criterion keeps its
     evaluation and the verdict cannot get worse when a satisfied inclusion is
     added (500 cases); an empty profile is never likely ineligible without a
     violation (500 cases); reordering criteria preserves verdict and counts
     (300 cases).
3. **Document store** (`crates/server/src/state.rs`, fixture in
   `fixtures.rs`): the fixture store now also writes `nct_index.json.zst`. New
   tests load `docs.jsonl.zst` through `AppState::load_with_ranking` and check
   meta/record/doc-id mapping against both files, and require garbage bytes,
   non-JSON content, malformed UTF-8 and a truncated frame to return
   `StateError` instead of panicking.
4. **Error paths** (`crates/server/src/routes.rs`,
   `crates/server/tests/startup_corruption.rs`): oversized bodies on both POST
   routes (400 over the match cap, 413 over axum's default limit, ignored body
   on reload), path traversal on `/api/v1/trial/..%2f..` and variants (404,
   detail still works), malformed UTF-8 (400 on the match body and the path
   segment; the query string is decoded lossily and answers 200 - never a
   panic), a failed reload of a missing index directory keeps serving with
   generation 0, the no-token reload body names `BROWS_PRIV_ADMIN_TOKEN`, and
   the binary exits non-zero without panicking when `--index` does not exist.
5. **Doc tests**: 16 examples were added across engine (add_document, parse,
   Field::as_str, tokenize, Bm25::search, Wand::search), indexer (crc32,
   SegmentManifest::parse/render, codec decode, postings decode,
   days_since_epoch) and eligibility (Criterion::new, LabComparator::symbol,
   evaluate_criterion, evaluate_ruleset, PatientProfile::age_years).

## Bug found and fixed

The strict bit-flip property aborted the test process with
`memory allocation of 25769803776 bytes failed`: the footer is outside the data
CRC, so a flip in `term_count` passed the checksum and
`SegmentReader::parse_dictionary` allocated `term_count` entries before
validating anything. `crates/indexer/src/segment_reader.rs` now bounds the
count by the dictionary section size (minimum entry is 25 bytes) before
allocating, and `corrupted_term_count_is_a_clean_error` pins the regression.
Reading a corrupted segment is now always a `SegmentError`, never an abort.

## Verification

| Command | Result |
| --- | --- |
| `cargo fmt --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| `cargo test --workspace` (debug) | 314 passed, 0 failed, 1 ignored |
| `cargo test --workspace --release` | 314 passed, 0 failed, 1 ignored |
| `cargo test --release -p browspriv-engine -- --ignored` | 1 passed: 100,000 queries, zero mismatches |

## Durations

| Run | Wall time |
| --- | --- |
| Debug workspace, before (includes compiling deps) | 28.2 s |
| Debug workspace, after (warm build) | 14.4 s |
| Release workspace, after (includes the full release build) | 1 m 46.7 s |
| 5,000-query differential | 6.79 s debug / 0.98 s release |
| 100,000-query differential | 18.87 s release (target was ~2 min) |
| 100,000-query differential, docs scored | WAND 12,847,247; MaxScore 12,439,959; BlockMaxWand 12,535,341 |

## Notes

- "Server 503 when the index dir is missing" is not the current contract: 503
  is returned only when the admin endpoint has no token configured
  (docs/logs/CP13.md). A missing index directory makes the binary exit
  non-zero at startup, and a reload of a missing pointer target answers 500
  while the old index keeps serving. The tests assert the actual behavior; no
  production behavior was changed for this.
- The storage ledger check was not run: it is unrelated to this work and the
  documented exception is unchanged.
