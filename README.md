# TrialScope

> **Live hosting is paused.** Cloud credits expired and the hosted demo at
> `trialscope.noblechicken.me` is offline (the AWS stack was removed; confirmed
> offline on 2026-12-28). The project is local-testing-first until a new
> deployment target is chosen: run it with `make local` and gate changes with
> `make local-smoke` (see [Run locally](#run-locally) and
> [docs/runbooks/local-testing.md](docs/runbooks/local-testing.md)).

A 9,000-study public demo of the engine described here. `TrialScope` is the
product name; the Rust crates, Python packages and AWS resources retain the
`browsPriv` name.

![TrialScope - search 9,000 clinical trials and read the eligibility criteria](web/public/og-image.png)

A from-scratch search and eligibility-matching engine over the public ClinicalTrials.gov registry.

Status: **checkpoints 1-21 substantially complete** (see docs/logs/ for per-checkpoint evidence). The eligibility ranking bar is met on TREC-PM relevance judgments, and the full-registry serving gate is met for short queries only; disk headroom remains tight. Progress is counted in sequential checkpoints, not dates; the map and the pre-registered gates live in [docs/checkpoints.md](docs/checkpoints.md), and the current re-evaluation is in [docs/ROADMAP.md](docs/ROADMAP.md).

## What it is

browsPriv indexes the public ClinicalTrials.gov registry with its own compressed inverted index, BM25F ranking over structured trial fields and Block-Max WAND retrieval, then adds an eligibility engine that parses each trial's free-text inclusion and exclusion criteria into structured rules, matches a described patient profile against them, and explains why a trial matched, was excluded or could not be decided. Quality claims are measured on judged biomedical collections against Lucene BM25, and every number is published - including where the engine loses.

> **Safety:** this is an informational and educational project, not a medical device, and not medical advice. It never replaces a clinician or the official registry entry. The full policy is in [docs/safety.md](docs/safety.md).

## Try it

Run the demo locally with `make local` and open <http://127.0.0.1:3000> (see [Run locally](#run-locally)):

1. Search a condition, an intervention, or an NCT ID.
2. Open a trial to see its parsed inclusion and exclusion criteria beside the source text.
3. Open **Match**, describe a de-identified profile, and read the satisfied, violated and unknown criteria. No account is required and the API does not log profile text; do not enter identifying information.

The demo indexes 9,000 studies from the 2026-12-06 snapshot, not the full registry. The full-scale measurements are in the table below.

## Run locally

Live cloud hosting is paused (see the note at the top), so the supported way
to use the product is the local stack. It runs the real server binary against
the data already on disk and serves the built site with a same-origin `/api`
proxy and the same routing the CDN provided.

Prerequisites: WSL2 Ubuntu (or Linux), the Rust toolchain, Node 20+ (the WSL
Node 18 already installed also works), Python 3.10+, and the data directories
`data/indexes/v2`, `data/parsed/v1`, `data/eligibility/v3` (they are
gitignored; see [docs/runbooks/local-testing.md](docs/runbooks/local-testing.md)
and [docs/runbooks/rebuild-index.md](docs/runbooks/rebuild-index.md)).

```sh
make local         # start the stack: web http://127.0.0.1:3000, API http://127.0.0.1:8080
make local-smoke   # start, run scripts/public_smoke.py against it, stop; non-zero on failure
make local-server  # API only on 127.0.0.1:8080
make local-web     # static web + /api proxy only on 127.0.0.1:3000
make local-build   # build target/release/browspriv-server and web/dist (VITE_API_BASE=)
```

- Web: <http://127.0.0.1:3000> (routes `/`, `/match`, `/about`, `/info`, `/glossary`).
- API: <http://127.0.0.1:8080> (`/healthz`, `/api/v1/stats`, `/api/v1/search?q=diabetes`, `/api/v1/trial/{id}`), also proxied at `/api/*` on port 3000.
- Everything binds `127.0.0.1` only; `Ctrl-C` stops both processes. No secrets and no network access at runtime.
- Docker alternative: `docker compose -f docker/compose.yaml up --build` — verified 2026-12-29 from the Windows Docker daemon (WSL integration is off on this host; see the runbook).

The full workflow, server environment variables, smoke-test options,
troubleshooting and UI audit commands are in
[docs/runbooks/local-testing.md](docs/runbooks/local-testing.md).

## Showcase

To present TrialScope live (for example to a manager): start the local stack
with `make local`, open <http://127.0.0.1:3000>, search a condition, open a
trial sheet, and run a match — then follow the timed run-of-show, talking
points, limitations and Q&A in [docs/SHOWCASE.md](docs/SHOWCASE.md).

## Architecture

```mermaid
flowchart LR
  A[ClinicalTrials.gov snapshot] --> B[Ingest and normalize]
  B --> C[Compressed inverted index]
  B --> D[Eligibility parser]
  C --> E[BM25F + Block-Max WAND]
  D --> F[Criterion matcher]
  E --> G[HTTP API]
  F --> G
  G --> H[React interface]
```

The engine library is deterministic and does no network I/O. Python runs offline at build time and hands versioned artifacts to the Rust serving path.

## Where it loses

- The public demo is a 9,000-study sample, not the full registry.
- At the 615,622-document serving index, short queries meet the 40 ms p95 target but long natural-language queries measure p95 95-120 ms.
- The eligibility result is measured on TREC-PM relevance grades, not clinical eligibility. It is a reading aid, not a decision.
- Condition slot recall is 0.49, the weakest parser slot.

These are not footnotes. They are the reasons the interface says "may be eligible based on the information provided" and shows unknown criteria as unknown.

## Headline numbers

Measured on the 9,000-study registry sample. Every number here is traceable to a measurement in [docs/benchmarks/summary.md](docs/benchmarks/summary.md); `scripts/claims_check.py` enforces that. TBD means not measured yet - no number here is estimated.

| Metric | Value |
|---|---|
| Trials indexed | 9,000 (API sample; registry total is larger) |
| Registry snapshot date | 2026-12-06 |
| Index size | 24.3 MB with positions for 9,000 trials (20.7 MB without, +17.4%); 21.2 MB with positions before the 2026-12-09 analyzer unification |
| Search latency (warm, WSL2 on Windows) | 9k sample: p50 0.3-4.1 ms, p95 max 8.0 ms (CP8). Full serving index (615,622 docs, CP-SERVING stage 4): short queries p50 11.2-12.8 / p95 14.6-24.0 ms, **target p95 <= 40 ms (met)**; long natural-language queries p50 51.7-53.9 / p95 95.1-120.2 ms (median 100.1), **interim target p95 <= 150 ms (met)**, 40 ms stretch goal **not met**. Per-class targets: [docs/benchmarks/latency-targets.md](docs/benchmarks/latency-targets.md) |
| nDCG@10 vs Lucene BM25 | nfcorpus 0.3096 vs 0.3218; scifact 0.6715 vs 0.6789 (Porter analysis) |
| **nDCG@10 on TREC Clinical Trials 2021** (375,580 trials, 75 patient queries, 35,832 judgments) | **0.4349 vs Lucene 0.3644 at matched k1/b** for the shipped system (+0.0706 [0.027, 0.115], p=0.0024), and 0.3652 vs 0.2928 at Lucene's default parameters. The gain is the served rule that scores a repeated query term once, not a better BM25: at Lucene's own query-term-frequency weighting our engine is 0.0302 behind (0.3342 vs 0.3644) |
| nDCG@10 with reranker (CV) | nfcorpus no gain; scifact +0.0339 ± 0.0266 (paired t = 2.85) |
| Eligibility parser (LLM-proxy labels, not hand labels) | kind macro F1 0.778 / 0.789 (two independent annotators); negation ~96%; condition recall 0.49; calibrated confidence ECE 0.013-0.022 |
| **Patient-to-trial ranking on TREC-PM 2019** (12,994 judged pairs, 485 Definitely Relevant) | **F1 0.1710 for Definitely-Relevant vs the rest at a 4.54% false-exclusion rate** (court bar: F1 >= 0.15 with <= 5%), up from 0.0755 / 0.41% for the rule verdict alone (paired delta +0.0990 [+0.0493, +0.1586]). nDCG@10 of the returned order 0.2317 vs 0.1890 (random 0.1327), and 0.5221 when the relevance score is used alone. The ranker is disease specificity + gene/variant + demographics; the rule verdict stays as the exclusion filter and explanation. TREC-PM grades are Definitely/Partially Relevant, not eligible/excluded, so this measures topical ranking (docs/benchmarks/eligibility-trec-pm.md, docs/research/ELIGIBILITY-RANKING.md) |
| Server memory | 102 MB RSS at 9k, 469 MB at 100k trials (full-registry extrapolation ~2.8 GB) |
| **Full registry, measured** (registry snapshot 615,411; serving index 615,622) | Store 888 MB, index 1.5 GB, build 396.92 s at 261 MB peak RSS, **server 2.06 GB idle** - so a 1 GB instance cannot serve it. Cold p50 583 ms / p95 2,876 ms at 98 segments; rebuilding at 8 M postings per segment gave 25 segments, **139 ms p50** and a 1.15 GB index. The serving path now uses the engine's Block-Max WAND and segment-parallel retrieval: median of three rounds, warm p50 13.7 ms / p95 100.1 ms over the eight search requests, with short queries at p95 14.6-24.0 ms and long natural-language queries at p95 95.1-120.2 ms (median 100.1) - the 40 ms target is met for the short class only. Full numbers: [docs/logs/CP-SERVING.md](docs/logs/CP-SERVING.md) |
| Monthly cost | Hosting paused 2026-12-28 (cloud credits expired); cost of the next deployment target TBD |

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
- [docs/runbooks/local-testing.md](docs/runbooks/local-testing.md) - local run, smoke test and UI audits while hosting is paused

## License

Code is MIT licensed (see [LICENSE](LICENSE)). Data, ontology and model licenses are recorded separately in [ATTRIBUTION](ATTRIBUTION).

## Author

Built by **Arpan Goyal**.

- LinkedIn: [arpangoyal97](https://www.linkedin.com/in/arpangoyal97/)
- GitHub: [NobleChicken97](https://github.com/NobleChicken97)
- Email: [arpangoyal2005@Gmail.com](mailto:arpangoyal2005@Gmail.com)
