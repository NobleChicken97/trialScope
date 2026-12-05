# browsPriv

A from-scratch search and eligibility-matching engine over the public ClinicalTrials.gov registry.

Status: **CP1 in progress**. Progress is counted in sequential checkpoints, not dates; the map and the pre-registered gates live in [docs/checkpoints.md](docs/checkpoints.md).

## What it is

browsPriv indexes the public ClinicalTrials.gov registry with its own compressed inverted index, BM25F ranking over structured trial fields and Block-Max WAND retrieval, then adds an eligibility engine that parses each trial's free-text inclusion and exclusion criteria into structured rules, matches a described patient profile against them, and explains why a trial matched, was excluded or could not be decided. Quality claims are measured on judged biomedical collections against Lucene BM25, and every number is published - including where the engine loses.

> **Safety:** this is an informational and educational project, not a medical device, and not medical advice. It never replaces a clinician or the official registry entry. The full policy is in [docs/safety.md](docs/safety.md).

## Headline numbers

Placeholders only. No number below is a result yet, and none will be filled in until it is measured.

| Metric | Value |
|---|---|
| Trials indexed | TBD |
| Registry snapshot date | TBD |
| Index size (percent of raw text) | TBD |
| Search latency p50 / p95 | TBD |
| nDCG@10 vs Lucene BM25 | TBD |
| Eligibility criterion-type F1 / slot F1 | TBD |
| Monthly cost | TBD |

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

## Documentation

- [docs/PRD.md](docs/PRD.md) - what to build (product requirements, v1.1)
- [docs/PLAN.md](docs/PLAN.md) - how the work is organized
- [docs/checkpoints.md](docs/checkpoints.md) - checkpoint map and pre-registered gates
- [docs/safety.md](docs/safety.md) - safety, privacy, legal and ethics policy
- [docs/adr/](docs/adr/) - architecture decision records

## License

Code is MIT licensed (see [LICENSE](LICENSE)). Data, ontology and model licenses are recorded separately in ATTRIBUTION (to be added).
