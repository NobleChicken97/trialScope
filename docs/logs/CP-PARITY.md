# CP-PARITY — served ranking versus the evaluated ranking

Date: 2026-12-09. Scope: audit technical debts #3 ("release gates are partly
decorative") and #4 ("the serving engine is a second implementation of the
ranking that is evaluated"). Roadmap 0.5.2 (partial) and 0.5.3.

## Answer

**No.** On the committed judged fixture, `GET /api/v1/search` does not rank
like `beir_eval`'s offline ranking. The ranking *implementations* do agree
exactly once the analyzer is held constant, so the divergence is the analyzer,
not WAND or the BM25F scorer.

| Collection | Queries | Differ | Order-only | Different set | nDCG@10 served | nDCG@10 offline |
|---|---:|---:|---:|---:|---:|---:|
| nfcorpus | 69 | 36 | 17 | 19 | 0.328664 | 0.323224 |
| scifact | 50 | 46 | 13 | 33 | 0.885579 | 0.879407 |

The nDCG values above use the server's fixed BM25 parameters (k1 = 1.2,
b = 0.75, no stemming) on both sides, so they are **not** comparable to the
committed release baseline (Porter, k1 = 0.9, b = 0.4: 0.3452 / 0.9324). They
are here to show that the two paths are not interchangeable, not as a quality
claim.

Two scoring models are also different by construction: the committed
relevance gate runs `beir_eval` without `--bm25f`, i.e. plain BM25 over the
single concatenated `title. text` field, while the server always scores BM25F
over its eight fields with weights title 2 / body 1. The parity test therefore
uses `beir_eval`'s BM25F mode with the server's weights, so the comparison
isolates the ranking implementation; a unified analyzer alone would still not
make the gated plain-BM25 number describe the served BM25F service.

Evidence: `crates/server/tests/http_relevance.rs`.

- `judged_fixture_http_ranking_matches_the_offline_evaluator` builds the
  trimmed BEIR corpus into a real segment index, sends every judged query
  through the axum router in process, writes TREC runs under
  `target/gates/http-relevance/{offline,aligned}/`, and compares the first ten
  corpus ids with
  `beir_eval`-equivalent scoring (`InMemoryIndex::add_document_fields` +
  `Bm25f`, title weight 2 / body 1, the server's production weights). It is
  `#[ignore]`d and asserts the exact ordered ids. Run it with
  `cargo test -p browspriv-server --test http_relevance judged_fixture -- --ignored --nocapture`;
  it fails by design with the divergences below.
- `analyzer_aligned_http_ranking_matches_the_engine_scorer` rebuilds the
  reference from the *same* `for_each_token` normalization the segment builder
  uses. Result: **0 of 119 queries differ**, the served nDCG equals the
  reference nDCG (0.328664 nfcorpus, 0.885579 scifact), and the per-rank BM25F
  scores agree to within 3.5e-6 (f32 accumulation order). This test runs in
  `cargo test --workspace` and passes.

## First divergences

nfcorpus (first five of 36):

```text
query PLAIN-2 "Do Cholesterol Statin Drugs Cause Breast Cancer?"
  served:  ["MED-14", "MED-10", "MED-1193", "MED-1227", "MED-1371", "MED-1204", "MED-1352", "MED-1207", "MED-1377", "MED-1151"]
  offline: ["MED-10", "MED-14", "MED-1193", "MED-1371", "MED-1204", "MED-1352", "MED-1207", "MED-1151", "MED-1362", "MED-1192"]
query PLAIN-23 "How to Reduce Exposure to Alkylphenols Through Your Diet"
  served:  ["MED-1386", "MED-1221", "MED-118", "MED-1174", "MED-1164", "MED-1169", "MED-1374", "MED-1371", "MED-1130", "MED-1170"]
  offline: ["MED-1386", "MED-1221", "MED-118", "MED-1174", "MED-1164", "MED-1169", "MED-1371", "MED-1374", "MED-1130", "MED-1170"]
query PLAIN-78 "What Do Meat Purge and Cola Have in Common?"
  served:  ["MED-335", "MED-1366", "MED-1352", "MED-1114", "MED-1253", "MED-1254", "MED-1106", "MED-1348", "MED-1227", "MED-1162"]
  offline: ["MED-335", "MED-1366", "MED-1352", "MED-1114", "MED-1253", "MED-1254", "MED-1106", "MED-1227", "MED-1348", "MED-1162"]
query PLAIN-307 "Vitamin D: Shedding some light on the new recommendations"
  served:  ["MED-714", "MED-716", "MED-919", "MED-962", "MED-994", "MED-1107", "MED-1272", "MED-398", "MED-1142", "MED-1253"]
  offline: ["MED-714", "MED-716", "MED-919", "MED-962", "MED-1107", "MED-1272", "MED-1342", "MED-398", "MED-1363", "MED-332"]
query PLAIN-332 "Can antioxidant-rich spices counteract the effects of a high-fat meal?"
  served:  ["MED-760", "MED-1383", "MED-1259", "MED-1324", "MED-1238", "MED-1395", "MED-1397", "MED-1199", "MED-1208", "MED-1309"]
  offline: ["MED-760", "MED-1238", "MED-1099", "MED-720", "MED-1383", "MED-1363", "MED-1324", "MED-1208", "MED-1176", "MED-1358"]
```

scifact (first five of 46):

```text
query 1 "0-dimensional biomaterials show inductive properties."
  served:  ["8290953", "4983", "45638119", "3203590", "14376683", "8774475", "12956194", "25254425", "4381486", "20888849"]
  offline: ["3203590", "45638119", "14376683", "25254425", "20888849", "1469751", "16284655", "16999023", "18399038", "70115"]
query 3 "1,000 genomes project enables mapping of genetic sequence variation consisting of rare variants with larger penetrance effects than common variants."
  served:  ["14717500", "13519661", "4414547", "14376683", "5304891", "30655442", "18340282", "19675911", "25254425", "13940200"]
  offline: ["14717500", "13519661", "4414547", "25254425", "14376683", "5304891", "30655442", "13940200", "11899391", "19675911"]
query 5 "1/2000 in UK have abnormal PrP positivity."
  served:  ["13734012", "103007", "11718220", "19675911", "18340282", "1084345", "24341590", "30655442", "15476777", "23649163"]
  offline: ["13734012", "103007", "1084345", "18340282", "11718220", "24341590", "15476777", "13843341", "28617573", "27873158"]
query 13 "5% of perinatal mortality is due to low birth weight."
  served:  ["7662395", "12779444", "19799455", "195689316", "16322674", "17450673", "36355784", "103007", "13230773", "2425364"]
  offline: ["7662395", "19799455", "12779444", "195689316", "36355784", "17450673", "103007", "16322674", "2425364", "13230773"]
query 36 "A deficiency of vitamin B12 increases blood levels of homocysteine."
  served:  ["11705328", "16256507", "19799455", "5152028", "3898784", "14407673", "2356950", "39368721", "36444198", "18670"]
  offline: ["11705328", "19799455", "16256507", "5152028", "3898784", "14407673", "39368721", "2356950", "36444198", "18670"]
```

## Diagnosis

Two analyzers are in use:

- `crates/indexer/src/fields.rs::for_each_token` (the segment builder and the
  server's query expansion): lowercase maximal runs of alphanumerics. Every
  other byte separates. `0-dimensional` → `0`, `dimensional`;
  `1/2000` → `1`, `2000`; `AMP-activated` → `amp`, `activated`;
  `1,000` → `1`, `000`.
- `crates/engine/src/tokenizer.rs::tokenize` (`beir_eval`, `InMemoryIndex`,
  and the query parser): keeps `-`, `.`, `/` and `+` inside a term when they
  connect alphanumerics, so `0-dimensional`, `1/2000` and `AMP-activated` are
  single terms.

The effect is pervasive, not limited to queries with punctuation:

- nfcorpus: 285 of 300 documents and 3 of 69 queries contain at least one
  joiner sequence (`- . / +` between alphanumerics).
- scifact: 294 of 300 documents and 13 of 50 queries do.
- Yet 36 of 69 nfcorpus queries and 46 of 50 scifact queries rank differently.
  Even `PLAIN-2` ("Do Cholesterol Statin Drugs Cause Breast Cancer?", no
  punctuation in the query) flips, because the indexed vocabulary, term
  frequencies and document/field lengths of its matching documents differ.

This is not a bug in the served scorer. Holding the analyzer constant makes
the two paths identical: same top ten, same order, and the same scores to
within 3.5e-6, 119 of 119 queries. The bug is that the documented nDCG numbers
and the served product describe different tokenization of the same text. It
also affects phrase matching (positions are token positions) and IDF (`df`
counts different terms).

A second, smaller semantic difference: `beir_eval`'s `Bm25f` scores a repeated
query term once per occurrence, while the server's `Retriever` keeps a
`seen_terms` set and scores it once ("a repeated term is not scored twice").
The fixture has repeated alphanumeric terms in 2 of 69 nfcorpus and 10 of 50
scifact queries (including common words such as "to", "of", "a"). This shifts
scores but the analyzer explains the bulk of the 36/46 differences; the
analyzer-aligned test deduplicates to the server's documented rule so that it
compares scoring, not this query policy. The two policies should be unified
together with the analyzer.

### Required fix (architectural, not attempted)

One tokenizer must be used by all three call sites: the indexer's field
extraction, the server's query expansion (`expand_term` in
`crates/server/src/search.rs`, which currently re-splits parser terms with
`for_each_token`), and the engine's evaluator. The smallest coherent change is
to make `browspriv_indexer::fields::for_each_token` and the server's query
expansion delegate to `browspriv_engine::tokenizer::tokenize`, bump the
segment/analyzer format version, and rebuild `data/indexes/v2` and the
fixtures. The structural fix in audit debt #4 remains the real one: move a
`SegmentIndex` into the engine behind the same scoring traits as
`InMemoryIndex`, so there is one ranking implementation and one analyzer.
Changing only the server side cannot work: the segment dictionaries already
store `0` and `dimensional`, so a query for `0-dimensional` would still miss.

After a unified analyzer, the committed relevance baseline must be re-measured
(the indexed vocabulary changes), and the size baseline in
`fixtures/judged/thresholds.json` may move slightly.

## Gate steps: before and after

Before this change, on a clean checkout (`data/` is gitignored):

| Gate step | Before | After |
|---|---|---|
| Rebuild judged fixture from BEIR zips | message: no zips, use committed fixture | unchanged |
| Relevance (`beir_eval` + `eval.cli`) | PASS, 2 collections | unchanged PASS |
| Build the tiny index | **SKIP** (no `data/parsed/v1`) | builds `fixtures/store` (2,059 docs, 1 segment) |
| Eligibility metrics | **SKIP** (no `fixtures/judged/eligibility.json`) | PASS: type F1 0.820, slot F1 0.637 |
| `eval_gate.py` | PASS relevance/latency, **SKIP eligibility**, **SKIP size** | PASS all four, exit 0 |
| Server smoke (`/healthz`, `/api/v1/stats`) | **SKIP** (no `data/indexes/v2`, `data/parsed/v1`) | starts on the fixture index; stats show 2,059 documents |
| Property-test slice | runs | unchanged |
| Blocking disk check | passes by construction on a runner | unchanged (follow-up below) |

`fixtures/judged/eligibility.json` is no longer used. The eligibility gate now
reads `target/gates/eligibility/eligibility.json`, produced in CI by scoring
the committed parser output (`fixtures/rules`, parser 2.0.0) against the
committed label slice (`fixtures/eligibility`, 858 labelled criteria from 75
trials, both LLM-proxy annotators as stored in `data/labeling/v1`). The
no-SKIP guarantee in `ci.yml` comes from passing `--latency-ms`,
`--index-bytes` and `--eligibility` unconditionally with `${VAR:?}` (a
missing measurement is a hard error). `eval_gate.py` now also fails, rather
than skips, when a supplied eligibility file is missing.

## Fixtures

| Artifact | Bytes | Contents |
|---|---:|---|
| `fixtures/store/docs.jsonl.zst` | 3,134,357 | 2,059 records (first 2,000 source records + all 75 labelled trials), 14,700,502 B uncompressed |
| `fixtures/store/nct_index.json.zst` | 11,227 | NCT id → line map |
| `fixtures/store/stats.json`, `manifest.json` | 1,032 | counts, selection rule, source/output hashes |
| `fixtures/rules/rules.jsonl.zst` | 1,250,851 | 30,625 criteria, parser 2.0.0 |
| `fixtures/rules/manifest.json` | 1,483 | counts, distributions, hashes |
| `fixtures/eligibility/labels.jsonl.zst` | 20,642 | 858 criteria / 75 trials / 1,716 rows (two labelers) |
| `fixtures/eligibility/manifest.json` | 512 | counts, labeler split, hashes |
| **Total** (`du -sb`) | **4,420,104** | ~4.2 MiB |

The built fixture index (`build_index --store fixtures/store`) is
**6,326,554 bytes** by `du -sb` (one segment, 71,870 terms, 663,615 postings).
Rebuilding the store, rules and labels reproduces identical SHA-256 hashes;
rebuilding the index is byte-identical (`diff -r`). `fixtures/judged` (1.1 MB)
is unchanged.

`fixtures/judged/thresholds.json` size baseline moved from 21,161,780 bytes
(the uncommitted 9,000-doc store) to 6,326,554 bytes (the committed fixture),
so the gate now measures the corpus CI actually builds. No gate threshold
(the pass/fail limits: 2% relevance drop, 0.60/0.50 eligibility floors, 3×
latency, 5% size growth) was changed.

## Verification run

All commands run from the repository root on 2026-12-09.

```text
cargo test -p browspriv-server --test http_relevance
  -> 1 passed (analyzer_aligned_http_ranking_matches_the_engine_scorer),
     1 ignored (judged_fixture_http_ranking_matches_the_offline_evaluator)

cargo test -p browspriv-server --test http_relevance judged_fixture -- --ignored --nocapture
  -> FAILED as documented: 36/69 nfcorpus and 46/50 scifact queries differ

cargo build --release -p browspriv-tools --bin beir_eval
for name in nfcorpus scifact; do beir_eval ... --k1 0.9 --b 0.4 --analysis porter; \
  python -m eval.cli ... --metrics ndcg@10; done
  -> ndcg@10 0.3452 (nfcorpus), 0.9324 (scifact)

# Reference fidelity: the CLI in the parity-test configuration matches the
# in-process reference's nDCG (0.323224 / 0.879407).
beir_eval ... --bm25f --title-weight 2 --body-weight 1 --k1 1.2 --b 0.75
  -> ndcg@10 0.3232 (nfcorpus), 0.8794 (scifact)

./target/release/build_index --store fixtures/store --out target/gates/index
  -> documents: 2059, segments: 1, terms: 71870, postings: 663615

PYTHONPATH=python python -m labeling.evaluate \
  --labels fixtures/eligibility/labels.jsonl.zst \
  --rules fixtures/rules/rules.jsonl.zst --out target/gates/eligibility
  -> kind macro F1 0.820, segmentation 96.2%

python scripts/eligibility_gate_metrics.py \
  --report target/gates/eligibility/report.json \
  --out target/gates/eligibility/eligibility.json
  -> type_f1 0.8197, slot_f1 0.6372

python scripts/eval_gate.py --metrics target/gates/metrics \
  --latency-ms 494 --index-bytes 6326554 \
  --eligibility target/gates/eligibility/eligibility.json
  -> PASS relevance nfcorpus, PASS relevance scifact, PASS eligibility type,
     PASS eligibility slot, PASS latency (494 ms vs 596 ms), PASS size
     (6,326,554 vs 6,326,554), GATE PASSED (exit 0)

browspriv-server --index target/gates/index --store fixtures/store \
  --rules fixtures/rules --addr 127.0.0.1:18081
  -> health ok; stats {"documents":2059,"segments":1,...}
```

`bash -n scripts/make_store_fixture.sh`, `ruff check` + `ruff format --check`
on the changed Python, and a YAML parse of `.github/workflows/ci.yml` are
clean. Every `run:` block in the workflow also passes `bash -n`.

## Follow-ups

- Unify the analyzer and move `SegmentIndex` into the engine (above). This is
  the remaining half of audit debt #4 and requires re-indexing and new
  relevance baselines. The duplicate-query-term policy should be unified in
  the same change.
- The blocking storage check still passes by construction on a GitHub runner
  (no WSL/Docker VHDs to measure); that is audit debt #3's storage sub-point
  and is outside this change.
- The eligibility gate is real but its labels are the project's existing
  LLM-proxy annotations, not human labels; the same caveat the labeling logs
  already state applies here. The fixture rules are parser 2.0.0; the
  deployed `data/eligibility/v1` store is still parser 1.0.0, so audit debt #1
  (deploy v2) remains open.
- `docs/adr/017-release-gate-thresholds.md` and
  `docs/benchmarks/ci-fixture.md` still describe the old 21 MB size baseline
  and the eligibility SKIP; they were outside this change's file scope and
  should be updated to point at this log and `fixtures/store`.
