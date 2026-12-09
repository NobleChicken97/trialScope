# browsPriv

A from-scratch search and eligibility-matching engine over the public ClinicalTrials.gov registry.

Status: **checkpoints 1-21 substantially complete** (see docs/logs/ for per-checkpoint evidence; storage cap and labeled eligibility evaluation remain open). Progress is counted in sequential checkpoints, not dates; the map and the pre-registered gates live in [docs/checkpoints.md](docs/checkpoints.md).

## What it is

browsPriv indexes the public ClinicalTrials.gov registry with its own compressed inverted index, BM25F ranking over structured trial fields and Block-Max WAND retrieval, then adds an eligibility engine that parses each trial's free-text inclusion and exclusion criteria into structured rules, matches a described patient profile against them, and explains why a trial matched, was excluded or could not be decided. Quality claims are measured on judged biomedical collections against Lucene BM25, and every number is published - including where the engine loses.

> **Safety:** this is an informational and educational project, not a medical device, and not medical advice. It never replaces a clinician or the official registry entry. The full policy is in [docs/safety.md](docs/safety.md).

## Headline numbers

Measured on the 9,000-study registry sample. Every number here is traceable to a measurement in [docs/benchmarks/summary.md](docs/benchmarks/summary.md); `scripts/claims_check.py` enforces that. TBD means not measured yet - no number here is estimated.

| Metric | Value |
|---|---|
| Trials indexed | 9,000 (API sample; registry total is larger) |
| Registry snapshot date | 2026-12-06 |
| Index size | 21.2 MB with positions (17.4 MB without, +21.3%) for 9,000 trials |
| Search latency (warm, WSL2 on Windows) | p50 0.3-4.1 ms across queries; p95 max 8.0 ms (CP8 measurement; target 40 ms) |
| nDCG@10 vs Lucene BM25 | nfcorpus 0.3091 vs 0.3218; scifact 0.6701 vs 0.6789 (Porter analysis) |
| **nDCG@10 on TREC Clinical Trials 2021** (375,580 trials, 75 patient queries, 35,832 judgments) | **0.3342 vs Lucene 0.3644 at matched k1/b** - we lose by 0.0302 [0.004, 0.058], p=0.024. Against Lucene's own default (0.9/0.4, 0.2928) we appear ahead, but that is a tuning artefact, not an engine win |
| nDCG@10 with reranker (CV) | nfcorpus no gain; scifact +0.0339 ± 0.0266 (paired t = 2.85) |
| Eligibility parser (LLM-proxy labels, not hand labels) | kind macro F1 0.778 / 0.789 (two independent annotators); negation ~96%; condition recall 0.49; calibrated confidence ECE 0.013-0.022 |
| Server memory | 102 MB RSS at 9k, 469 MB at 100k trials (full-registry extrapolation ~2.8 GB) |
| Monthly cost | TBD actual; staging is deployed and runs on free-plan credits (expire 2027-01-13) within a 10 USD/month budget alarm |

## Repository layout

```
crates/        Rust workspace: engine, indexer, server, eligibility, tools
python/        Python packages: ingest, nlp, eligibility_parser, ranker, bench, eval
web/           React + TypeScript frontend (static build)
infra/         Terraform modules and environments
docker/        Dockerfiles and the local compose stack
docs/          PRD, plan, checkpoints, safety, ADRs, benchmarks, runbooks, API docs
data/          Pinned input data and fetch scripts (gitignored)
fixtures/      Small committed corpora and labeled samples
scripts/       Developer scripts, including the disk report
```

The engine library is deterministic and does no network I/O. The Python tooling is offline: ingestion, text processing, eligibility parsing and ranker training run at build time and hand versioned artifacts to the Rust serving path.

## Release safety

The pipeline enforces pre-registered gates on relevance, eligibility, latency and size. A demo branch with an intentionally harmful change (Porter stemming off) is blocked by the relevance gate in CI: [run 47625558081](https://github.com/NobleChicken97/trialScope/actions/runs/47625558081) on `demo/harmful-change` fails while `main` stays green.

## Documentation

- [docs/ROADMAP.md](docs/ROADMAP.md) - ordered work programme (8 waves, dependency-ordered)
- [docs/research/EXPANSION-CATALOG.md](docs/research/EXPANSION-CATALOG.md) - 36 researched candidate additions with verification methods
- [docs/research/AUDIT.md](docs/research/AUDIT.md) - claim-by-claim audit and ranked technical debt
- [docs/benchmarks/summary.md](docs/benchmarks/summary.md) - every headline number with its source
- [docs/PRD.md](docs/PRD.md) - what to build (product requirements, v1.1)
- [docs/PLAN.md](docs/PLAN.md) - how the work is organized
- [docs/checkpoints.md](docs/checkpoints.md) - checkpoint map and pre-registered gates
- [docs/safety.md](docs/safety.md) - safety, privacy, legal and ethics policy
- [docs/adr/](docs/adr/) - architecture decision records
- [docs/CI.md](docs/CI.md) - what each CI job proves and how to reproduce it locally

## License

Code is MIT licensed (see [LICENSE](LICENSE)). Data, ontology and model licenses are recorded separately in [ATTRIBUTION](ATTRIBUTION).
