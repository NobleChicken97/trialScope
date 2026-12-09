# CI judged fixture and release gates

The `gates` job in `.github/workflows/ci.yml` enforces the release gates from
PRD section 15.5 against a small judged fixture: relevance, eligibility,
latency and size, plus the blocking storage check. The thresholds are the
pre-registered v1 numbers in [docs/checkpoints.md](../checkpoints.md).

Everything lives under `fixtures/judged/` and is committed, because `data/`
is not (`data/` holds the BEIR zips and is gitignored).

## Fixture

`bash scripts/make_fixture.sh` rebuilds it from `data/judged/beir/<collection>.zip`
(fetched by `scripts/fetch_beir.sh`). The script prefers `.venv/bin/python` and
falls back to `python3`; it only needs the stdlib.

Rule, applied per collection (documented in the script header):

- **Documents** - judged-first order: documents referenced by the BEIR test
  qrels in corpus order, then the remaining documents in corpus order,
  truncated to 300.
- **Queries** - judged queries that keep at least one judgment after the
  truncation, in `queries.jsonl` order; nfcorpus keeps all of them, scifact is
  capped at 50.
- **Qrels** - the test qrels filtered to the kept documents and queries.
- Corpus records keep `_id`, `title`, `text` (what `beir_eval` reads);
  queries keep `_id`, `text`. JSON is re-serialized with sorted keys and
  compact separators, so reruns are byte-identical (the manifest hash is
  stable across runs).

| Collection | Documents | Queries | Judgments |
| --- | --- | --- | --- |
| nfcorpus | 300 | 69 | 797 |
| scifact | 300 | 50 | 60 |

Total fixture size: **1.1 MB**. `manifest.json` records the source zip SHA-256,
the counts and the output file hashes.

## Baseline (committed)

`fixtures/judged/baseline.json` holds nDCG@10 per collection, produced with
Porter stemming at the Lucene parameter set (k1=0.9, b=0.4), the ADR 003
default:

```bash
cargo build --release -p browspriv-tools --bin beir_eval

for name in nfcorpus scifact; do
  ./target/release/beir_eval \
    --corpus "fixtures/judged/$name/corpus.jsonl" \
    --queries "fixtures/judged/$name/queries.jsonl" \
    --out "target/gates/runs/$name.run" \
    --k1 0.9 --b 0.4 --hits 1000 --analysis porter
  PYTHONPATH=python .venv/bin/python -m eval.cli \
    --run "target/gates/runs/$name.run" \
    --qrels "fixtures/judged/$name/qrels.tsv" \
    --qrels-format beir \
    --metrics ndcg@10
done
```

| Collection | nDCG@10 | Judged queries |
| --- | --- | --- |
| nfcorpus | 0.3470 | 69 |
| scifact | 0.9324 | 50 |

The values are higher than the full-corpus numbers in
[ours-vs-lucene.md](ours-vs-lucene.md) because the fixture keeps mostly judged
documents; the gate only compares a run against this committed baseline, it
does not restate the full-corpus quality. Both were re-measured on 2026-12-09
after the analyzer unification (`beir_eval` now also scores a repeated query
term once, the served rule); nfcorpus moved from 0.3452 to 0.3470, scifact
was unchanged. See [CP-PARITY](../logs/CP-PARITY.md).

## Thresholds (`fixtures/judged/thresholds.json`)

| Gate | Threshold | Notes |
| --- | --- | --- |
| Relevance | nDCG@10 drop <= 2% relative vs `baseline.json`, per collection | docs/checkpoints.md v1 |
| Eligibility | criterion-type macro-F1 >= 0.60, slot F1 >= 0.50 | SKIP until an eligibility run exists |
| Latency | fixture `beir_eval` wall time <= 3x `baseline_ms` (596 ms) | gross-regression check, see below |
| Size | fixture index growth <= 5% vs `baseline_bytes` (6,895,945) | always measured, from the committed `fixtures/store`; re-baselined 2026-12-09 after the analyzer unification |
| Storage | ledger total <= 15 GB | `scripts/disk_check.sh`, blocking |

## Gate script

`scripts/eval_gate.py` reads the metrics and the thresholds file and exits
non-zero on a breach:

```bash
# metrics: a directory of <collection>.txt eval-CLI outputs, or a JSON file
.venv/bin/python scripts/eval_gate.py \
  --metrics target/gates/metrics \
  --latency-ms 596 \
  --index-bytes 6895945
```

It prints one PASS / FAIL / SKIP line per check, then a summary. Exit status:
0 when every gate passes or skips, 1 on a breach, 2 on a usage or input error.
Eligibility metrics come from `--eligibility FILE` (or `eligibility.json` in
the metrics directory); while no eligibility run exists it prints
`SKIP eligibility`.

## How the CI job runs it

The `gates` job (after `rust` and `python`) detects the fixture, sets up
Python 3.12 and the pinned Rust toolchain, rebuilds the fixture only when the
BEIR zips are present, builds `beir_eval`, times both fixture runs (summed
into `GATE_LATENCY_MS`), scores them with the eval CLI, builds `build_index`
over the committed `fixtures/store` (2,059 records; its byte size goes into
`GATE_INDEX_BYTES`), evaluates the gates, and finally runs
`bash scripts/disk_check.sh` as a blocking step. The measurement arguments
are passed with `${VAR:?}`, so a missing latency or index size is a hard
error rather than a silent SKIP.

## Why 3x and not 20%

`docs/checkpoints.md` says "no stage regression > 20%" for the latency gate.
That number is meant for the search-benchmark stage timings (p95 over many
queries). A whole-fixture run is sub-second, so on a shared CI runner it is
dominated by process start, cold page cache and runner noise: warm reruns of
the same command measured 113-545 ms against the 596 ms cold baseline. A 20%
band would flap constantly. The 3x ceiling catches a gross regression (an
accidental quadratic scan, a broken analyzer) and nothing subtler - the real
latency work stays in the benchmark report. If the gate ever trips only
because of runner cold start, re-record `baseline_ms` with a note here; do not
loosen `max_ratio` silently.

## Harmful change demonstration

`fixtures/judged/harmful-change.patch` forces Porter stemming off in the
`--analysis porter` branch of `beir_eval`. Expected: scifact nDCG@10 falls from
0.9324 to 0.9105 (-2.35%), past the 2% limit, and `eval_gate.py` exits 1;
nfcorpus falls only -1.01% and stays green, which is why each collection is
checked separately. The captured run and the revert are in
[docs/logs/CP20.md](../logs/CP20.md); `fixtures/judged/README.md` has the
apply/revert commands.
