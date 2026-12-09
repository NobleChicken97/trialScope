# ADR 017: Release gate thresholds

- Status: Accepted (CP20); the workflow runs on GitHub (run history, including the
  latest green run: https://github.com/NobleChicken97/trialScope/actions)
- Related: PRD v1.1 section 15.5 and D12, `docs/checkpoints.md` (pre-registered gates),
  `docs/logs/CP20.md`, `docs/benchmarks/ci-fixture.md`, `fixtures/judged/`,
  `scripts/eval_gate.py`, `.github/workflows/ci.yml`

## Context

PRD 15.5 lists the release gates a from-scratch search engine needs: relevance,
eligibility, latency, size, plus correctness, storage, privacy and safety wording.
Decision D12 says the numbers are pre-registered in `docs/checkpoints.md`, and lowering
one after seeing results is the failure mode the registration exists to prevent. The
gates have to run in CI on a small judged fixture (the full collections are too slow)
and must demonstrably block a harmful change.

## Decision

Adopt the v1 gate table as the contract (`docs/checkpoints.md`):

| Gate | v1 threshold | Enforced by |
|---|---|---|
| Correctness | zero top-k mismatches vs exhaustive on 100,000 randomized queries (Tier 0) | CI differential test |
| Relevance (fixture) | nDCG@10 <= 2% relative drop vs committed baseline | CI relevance gate |
| Relevance (full) | plain BM25F nDCG@10 within 5% of Lucene BM25 per collection; any variant losing > 1% published under "Where TrialScope loses" | benchmark report |
| Eligibility parsing | criterion-type macro-F1 >= 0.60 and slot F1 >= 0.50 | CI eligibility gate |
| Matching | false-exclusion <= 10% on judged-eligible trials at default; full tradeoff curve reported | benchmark report |
| Latency | p95 <= 40 ms search, <= 300 ms match (Tier 1); CI: <= 3x baseline | CI latency gate |
| Index size | fixture index growth <= 5% per change | CI size gate |
| Storage | <= 15GB at CI check (hard cap 16GB incl. WSL2/Docker vdisks) | local/CI storage check |
| Privacy | zero profile text in logs, caches or disk | CI privacy test |
| Safety wording | zero definitive "you are eligible" phrasing | CI safety test |

Numbers may be raised freely; lowering one requires a note in `docs/checkpoints.md`
stating old value, new value and reason.

The storage row above is the v1 value; it was superseded on 2026-12-09 by a 40GB
total cap and a 38GB CI threshold (`docs/checkpoints.md`, storage decision
2026-12-09). The other rows are current.

## Evidence

The CI fixture is a deterministic trim of the BEIR collections: 300 documents per
collection, 69 nfcorpus queries with 797 judgments and 50 scifact queries with 60
judgments, 1.1MB total, manifest hash stable across reruns. Baseline (Porter, k1=0.9
b=0.4) is nDCG@10 0.3452 (nfcorpus) and 0.9324 (scifact).

- Clean tree: every measured gate PASS, exit 0.
- Harmful change (`--analysis porter` no longer stems): scifact nDCG@10 0.9105 vs
  0.9324 = **2.35% relative drop > 2%**, gate FAILS with exit 1. Reverting restores PASS.
- Failure paths exercised: latency 2,000 ms fails, index 30,000,000 bytes fails, a low
  eligibility metrics file fails on type F1, a JSON metrics file is accepted.
- Latency gate revision: the original "no stage regression > 20%" was replaced by
  "<= 3x baseline" (596 ms). A sub-second fixture run is noise-dominated - warm reruns
  measured 113-545 ms - so a 20% band would flap; the 3x ceiling catches gross
  regressions. Old value 20%, new value 300%, reason recorded in `docs/checkpoints.md`
  and `docs/benchmarks/ci-fixture.md`.

## Alternatives

- **No numerical gates** (rejected): the project's point is measured quality, and a
  gate demonstrated blocking a harmful change is a deliverable.
- **Keep 20% latency band** (rejected): flaky on shared CI; the 3x ceiling is honest about what a whole-fixture timing can detect.
- **Gate on the full collections in CI** (rejected): minutes per run and dataset downloads; the trimmed fixture is the regression detector, full runs stay in the benchmark report.
- **One aggregate quality score** (rejected): hides which dimension regressed; per-gate PASS/FAIL lines name it.

## Consequences

- Gates are floors, not aspirations: a checkpoint does not pass if a gate it touches
  is red.
- The eligibility gate currently SKIPs: thresholds are committed but no eligibility
  run exists on the fixture yet.
- The size gate SKIPs in CI unless the parsed store is present. The local storage
  ledger measured 19.48GB on 2026-12-09; `scripts/disk_check.sh` still compares against
  the old 15GB threshold, while the recorded cap is 40GB total / 38GB CI
  (`docs/checkpoints.md`, storage decision 2026-12-09). Aligning the script is a
  follow-up; the ledger is no longer a blocking exception.
- The workflow runs on every push and pull request, and nightly at 03:17 UTC
  (`.github/workflows/ci.yml`, `docs/CI.md`). The run history is at
  https://github.com/NobleChicken97/trialScope/actions. `README.md` records run
  47625558081 failing on `demo/harmful-change` by design while `main` stays green.
- The matching false-exclusion gate has no labeled data to run on yet, so it is a
  declared target.
