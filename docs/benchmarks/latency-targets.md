# Latency targets (policy, not measurements)

The single "40 ms p95" line was a useful early target but it hid two different
query classes. These are the published per-class targets. Targets are policy,
not measurements; the measured values come from
[docs/logs/CP-SERVING.md](../logs/CP-SERVING.md) and
[docs/benchmarks/summary.md](summary.md).

| Class | Target p95 | Measured p95 | Status |
|---|---|---:|---|
| Short queries (the short class in CP-SERVING) | <= 40 ms | 14.6-24.0 ms | **met** |
| Long natural-language queries (the long class in CP-SERVING) | <= 150 ms interim | 95.1-120.2 ms (median 100.1) | **met** |
| Long natural-language, stretch | <= 40 ms | 95.1-120.2 ms | **not met** |

## Why 150 ms interim

- The 40 ms line was set for the whole serving path before the query classes
  were measured. Short queries now meet it; long queries score 61k-196k
  documents and do not.
- 150 ms is a ceiling for the current hardware and full-registry build, not a
  user-facing promise. It is a stopping condition for the current architecture:
  if a change makes the long class worse than 150 ms p95, that is a regression
  even if the stretch target is still far away.
- The 40 ms stretch target stays public and unmet. The project does not claim
  otherwise.
- The 2026-12-13 court found that closing the stretch gap is not the next major
  investment without demand evidence. The target remains a measured debt, and
  the per-class split is the honest way to state it.

## What would change the target

- Real query-shape measurement (length buckets, no query text) showing long
  queries are common and abandonment is material.
- A priced instance/architecture that makes the long class cheaper to serve.
- A judged nDCG re-check if planner pruning is used to hit a tighter budget.

Until then, the short target is a service-level statement and the long target
is an interim engineering budget.
