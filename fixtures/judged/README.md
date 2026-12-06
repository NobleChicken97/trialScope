# Trimmed judged fixture (CI release gates)

Everything here is generated or gate input for the CP20 release gates
(PRD section 15.5). The BEIR source zips live in `data/judged/beir/`, which is
not committed; `scripts/make_fixture.sh` rebuilds the fixture from them
deterministically. `docs/benchmarks/ci-fixture.md` has the rule, the baseline
command and the gate wiring.

| File | Purpose |
|------|---------|
| `<collection>/corpus.jsonl`, `queries.jsonl`, `qrels.tsv` | trimmed judged inputs (nfcorpus, scifact) |
| `manifest.json` | source zip hashes, counts and output hashes |
| `baseline.json` | committed nDCG@10 per collection (Porter, k1=0.9, b=0.4) |
| `thresholds.json` | pre-registered v1 thresholds (docs/checkpoints.md) |
| `harmful-change.patch` | demonstration patch, never applied on main |

## harmful-change.patch

A deliberately harmful change used to prove the relevance gate blocks it: it
forces Porter stemming off in `crates/tools/src/bin/beir_eval.rs` (the
`--analysis porter` branch keeps the label but stops stemming). On the
committed fixture this drops scifact nDCG@10 from 0.9324 to 0.9105 (-2.35%),
past the pre-registered 2% limit, so `scripts/eval_gate.py` exits non-zero.
nfcorpus drops only -1.04% and stays green, which is the point of checking
each collection separately.

Apply, run and revert (from the repo root):

```bash
patch -p1 < fixtures/judged/harmful-change.patch
cargo build --release -p browspriv-tools --bin beir_eval
# ... run the fixture gates, capture the FAIL ...
patch -R -p1 < fixtures/judged/harmful-change.patch   # revert
```

The captured failing run is recorded in `docs/logs/CP20.md`.
