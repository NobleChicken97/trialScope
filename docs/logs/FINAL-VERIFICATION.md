# Final verification sweep - browsPriv

- Sweep date: 2026-12-06
- Repo: /root/projects/trialscope (WSL2 Ubuntu), no git metadata in the working tree
- Toolchain: rustc/cargo 1.100.1, Python 3.12.3 (.venv), node v18.19.1, npm 9.2.0
- Scope: every check in the verification brief. No fixes were made; this report is the deliverable.
- Concurrency: another worker was editing docs/adr and docs/PLAN.md. Neither path was touched by this sweep, and no result below is attributable to that worker.
- Repo gate: .codegraph = False (no CodeGraph index in this repo; normal search used).

## Summary table

| Component | Command | Result | Count / evidence |
| --- | --- | --- | --- |
| Rust format | `cargo fmt --check` | PASS | exit 0, no diff |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` | PASS | exit 0, no warnings |
| Rust tests | `cargo test --workspace` | PASS | 277 passed, 0 failed across all binaries; doc-tests 0 |
| Python tests | `PYTHONPATH=python .venv/bin/python -m pytest python/tests` | PASS | 213 passed in 2.81s |
| Python lint | `.venv/bin/ruff check python` | PASS | All checks passed! |
| Web tests | `cd web && npm test` (vitest run) | PASS | 8 test files, 36 tests passed |
| Web build | `cd web && npm run build` (tsc -b && vite build) | PASS | 48 modules; dist: index.html 0.68 kB, css 12.94 kB, js 174.63 kB |
| Storage ledger | `bash scripts/disk_check.sh` | FAIL | 18.35 GB > 15 GB CI threshold (hard cap 16 GB) |
| Fixture relevance - nfcorpus | `beir_eval` + `eval.cli` (Porter, k1=0.9, b=0.4) | PASS | nDCG@10 0.3452 vs baseline 0.3452 (relative drop 0.00% <= 2%) |
| Fixture relevance - scifact | `beir_eval` + `eval.cli` (Porter, k1=0.9, b=0.4) | PASS | nDCG@10 0.9324 vs baseline 0.9324 (relative drop 0.00% <= 2%) |
| Fixture latency | timed `beir_eval` runs, summed | PASS | 434 ms (nfcorpus 222 + scifact 212) vs 596 ms baseline: 0.73x, limit 3.0x = 1788 ms |
| Fixture index size | `build_index --store data/parsed/v1`, `du -sb` | PASS | 22,046,956 B vs 21,161,780 B baseline: +4.18%, limit 5% = 22,219,869 B |
| Eligibility gate | `eval_gate.py` | SKIP | no eligibility run exists yet (no `fixtures/judged/eligibility.json`) |
| Release gate overall | `scripts/eval_gate.py --metrics target/gates/metrics --latency-ms 434 --index-bytes 22046956` | PASS | GATE PASSED, exit 0 |
| Fixture rebuild | `scripts/make_fixture.sh` | NOT RUN | see note below |

### cargo test per crate (277 total)

| Crate | Passed | Breakdown |
| --- | --- | --- |
| browspriv-eligibility | 30 | lib 23, metamorphic 5, wording 2 |
| browspriv-engine | 90 | lib 90 |
| browspriv-indexer | 74 | lib 48, index_build 9, segment_format 17, build_index bin 0 |
| browspriv-server | 71 | lib 68, http_fuzz 1, startup_corruption 2, main and benches 0 |
| browspriv-tools | 12 | loadgen 7, rerank_eval 5, others 0 |
| doc-tests (5 crates) | 0 | no doctests |

## Failures

### Storage ledger (RED)

```
FAIL: storage ledger total 18.35 GB exceeds the 15 GB CI threshold
```

`disk_report.sh --machine` rerun a few minutes later (shared machine, builds active):

```
TOTAL_GB=18.37
VDISK_GB=17.07
TOTAL_CAP_GB=16
CI_THRESHOLD_GB=15
```

The virtual disks (WSL2 and Docker) account for 17.07 GB of the total. This is the
already-recorded exception in docs/checkpoints.md (dated 2026-12-06): the ledger is
over the 16 GB hard cap because of the virtual disks, and the cap is not changed.
Per the strictness rule, an over-target ledger is RED even though every test and
gate passes.

No other command failed. Nothing in this sweep points at the concurrent worker.

## What is green / what is red

GREEN
- Rust: fmt, clippy (-D warnings), and all 277 workspace tests.
- Python: ruff clean, 213 tests pass.
- Web: 36 tests pass, production build succeeds.
- Release gates on the judged fixture: relevance (both collections exactly at baseline), latency (0.73x of baseline), index size (+4.18% <= 5%). Gate script exits 0.
- Committed fixture integrity: all six fixture files match the SHA-256 hashes in manifest.json.

RED
- Storage ledger: 18.35 GB (disk_check) / 18.37 GB (disk_report rerun) against the 15 GB CI threshold and 16 GB hard cap. Documented exception, still RED.

SKIP
- Eligibility gate: no eligibility run exists yet, so eval_gate.py prints `SKIP eligibility`.

## Notes

- Fixture rebuild: the BEIR zips exist under data/judged/beir, so CI would run
  `bash scripts/make_fixture.sh`. That script rewrites tracked files under
  fixtures/judged/, and this sweep was constrained to write only this report.
  Instead, the committed fixture was verified read-only against manifest.json:
  corpus.jsonl, queries.jsonl and qrels.tsv for both collections match their
  recorded SHA-256 hashes exactly.
- The index was rebuilt from scratch for the size gate: build_index over
  data/parsed/v1 (9000 documents, 2 segments, 209,908 terms, 2,902,157 postings,
  build time 4.72 s, peak RSS 175.7 MiB).
- The storage number moved slightly between the two measurements (18.35 -> 18.37 GB)
  because the machine is shared and builds were running; the verdict is unchanged.
