# TrialScope - Master Plan

Version: 1.0
Status: Active
Sources of truth: docs/PRD.md (what to build), docs/checkpoints.md (gate order + pre-registered gates), docs/PLAN.md (this file: how work is organized).

No dates. Progress is counted in checkpoints: CP1 ... CP26. A checkpoint is done
only when its exit evidence exists in the repository.

---

## 1. Scope

In scope
- A from-scratch search engine over the ClinicalTrials.gov registry snapshot:
  ingestion, biomedical text analysis, compressed inverted index, BM25F,
  Block-Max WAND, query server, explanations.
- An eligibility engine: criteria parsing into structured rules, patient-profile
  matching with an explicit unknown state, criterion-level explanations.
- A learned reranker (LightGBM) with Rust serving parity.
- A web demo (search, filters, match mode, trial detail, stats) with the safety
  statement on every page.
- AWS deployment on free-tier-eligible services with Terraform, Docker, CI/CD
  and release gates.
- Measured evaluation on judged biomedical collections against Lucene, with a
  published "Where TrialScope loses" section.

Out of scope (hard)
- No medical advice, diagnosis or treatment ranking. Not a medical device.
- No real patient data, no accounts, no tracking, no generative chat.
- No Lucene/Tantivy/Elasticsearch in the serving path.
- No GPU, no non-free-tier AWS services (EKS, NAT gateway, ALB, Fargate).
- No employer data, tools or terminology.

## 2. Deliverables at v1.0 (CP26)

Repository
- [ ] Working monorepo: crates/, python/, web/, infra/, docker/, docs/, scripts/
- [ ] docs/PRD.md, docs/PLAN.md, docs/checkpoints.md, docs/formats.md
- [ ] ADRs 001-018 (docs/adr/)
- [ ] ATTRIBUTION file with every dataset, ontology and model license
- [ ] docs/safety.md, limitations page, privacy page, reproduction guide
- [ ] OpenAPI spec for the public API

Engine and data
- [ ] Reproducible Tier 1 index build (identical checksums on rebuild)
- [ ] Differential-tested pruned retrieval (BMW/WAND/MaxScore vs exhaustive)
- [ ] Compression + pruning benchmark tables with raw data
- [ ] Eligibility parser + matcher with labeled evaluation and error analysis

Product
- [ ] Public HTTPS demo (or static fallback) with search, filters, match mode, explanations
- [ ] Per-result ranking and eligibility explanations
- [ ] Atomic index version swap + rollback demonstrated
- [ ] Observability: metrics, dashboards, alerts, runbooks

Proof
- [ ] Benchmark report vs Lucene on named collections, with confidence intervals
- [ ] "Where TrialScope loses" section
- [ ] README headline numbers
- [ ] Demo video (2-3 minutes)
- [ ] CI run showing a harmful change blocked by a gate
- [ ] Disk report under the 16GB hard cap

## 3. Prerequisites and access checklist

Accounts and access
- [ ] AWS account with MFA; Billing/Free Tier rules recorded in docs/budget.md; budget alarm + zero-spend alert
- [ ] GitHub repository + Actions (OIDC role plan for AWS)
- [ ] TREC / ir_datasets access confirmed for the judged collections (CP2)
- [ ] Internship agreement reviewed for outside-project/IP terms

Local toolchain (WSL2 Ubuntu at /root/projects/trialscope)
- [ ] Rust (already installed), cargo-fuzz
- [ ] Python 3 + venv, pip
- [ ] Java (for Pyserini/Lucene baselines)
- [ ] Node.js + npm (frontend)
- [ ] Docker Desktop with WSL2 backend
- [ ] jq, file, build-essential (not yet installed)
- [ ] .wslconfig memory/CPU limits; .gitattributes with LF

Data (all pinned, all gitignored)
- [ ] ClinicalTrials.gov bulk snapshot (date + checksum recorded)
- [ ] BEIR collections: TREC-COVID, NFCorpus, SciFact
- [ ] TREC Clinical Trials collections where obtainable
- [ ] MeSH, RxNorm, ICD-10 subset

## 4. Checkpoint todo breakdown

Status is tracked in docs/logs/; the checklist below is the original plan. See docs/checkpoints.md notes for gate changes.

### Phase A - Foundations (CP1-CP4)

CP1 - Setup & measurement
- [ ] Monorepo skeleton, toolchain pins, pre-commit hooks, Makefile, license
- [ ] CI skeleton (lint + test)
- [ ] AWS hygiene: MFA, budget alarm, zero-spend alert, OIDC plan
- [ ] docs/budget.md with free-tier rules and end dates
- [ ] Registry snapshot downloaded, date + checksum recorded, disk measured
- [ ] scripts/disk_report.sh covering Windows + WSL + virtual disks
- [ ] ADR 001 + docs/safety.md draft + README skeleton
- [ ] Name/domain availability check

CP2 - Data access
- [ ] Judged collections confirmed with licenses and access steps
- [ ] Pyserini installed; NFCorpus + SciFact indexed; BM25 baselines recorded
- [ ] MeSH/RxNorm downloaded, licenses checked, sizes noted
- [ ] docs/formats.md draft
- [ ] Streaming parser for 1,000 studies + schema test

CP3 - Ingestion
- [ ] Stream parser over the full snapshot
- [ ] Normalized schema, partial dates, status/recency handling
- [ ] Manifest (snapshot date, counts, checksums, parser version)
- [ ] Stats report (status, phase, condition frequency, missing fields)
- [ ] Compressed document store + NCT lookup; byte-identical rerun test

CP4 - First search (M1)
- [ ] Biomedical tokenizer v1
- [ ] In-memory inverted index + BM25 over the full snapshot
- [ ] CLI search
- [ ] First judged evaluation (NFCorpus, SciFact) next to Lucene
- [ ] Milestone: benchmark table committed

### Phase B - Index engineering (CP5-CP8)

CP5 - Disk index
- [ ] External-memory sort-based builder (configurable memory bound)
- [ ] Immutable segments + checksums + manifest
- [ ] mmap segment reader; attribute columns
- [ ] Property tests (posting round-trips, block boundaries, dictionary)

CP6 - Compression
- [ ] vbyte and SIMD schemes; block layout; skip data
- [ ] Measurements: bytes/posting, index size, decode throughput
- [ ] Freeze on-disk format (ADR 007-008)

CP7 - Pruning
- [ ] Exhaustive reference scorer
- [ ] WAND, MaxScore, Block-Max WAND
- [ ] Differential tests including filters

CP8 - Profiling & write-up (M2)
- [ ] Latency tables per scheme and algorithm
- [ ] ADRs 007-009 merged
- [ ] Milestone: size + latency report

### Phase C - Language and concepts (CP9-CP13)

CP9 - Tokenizer and stemming
- [ ] Tokenizer variants; stemming ablation (none/light/Porter)
- [ ] ADR 003

CP10 - Concepts and cost decision
- [ ] Concept matcher over MeSH/RxNorm/ICD (Aho-Corasick or trie)
- [ ] Abbreviation list with ambiguity flags
- [ ] Query expansion with weights; ablation on judged data
- [ ] Server memory measured; Option A vs B decided; docs/budget.md updated

CP11 - Ranking and filters
- [ ] BM25F weights tuned by topic-level CV
- [ ] Pre vs post filter integration measured (ADR 010)
- [ ] Phrase queries/positions where measured useful

CP12 - First deployment
- [ ] Terraform: S3 + CloudFront + compute; remote state
- [ ] Staging stack over HTTPS; manual pipeline; basic metrics

CP13 - Server hardening (M3)
- [ ] Rate limits, input caps, timeouts
- [ ] Snippets with highlighting
- [ ] Atomic index swap + rollback drill
- [ ] Milestone: Tier 1 served live from staging

### Phase D - Eligibility engine (CP14-CP18)

CP14 - Labeling start
- [ ] Labeling tool/workflow
- [ ] First 75 trials labeled (pre-annotated by the rule parser)
- [ ] Segmentation + criterion-type baseline

CP15 - Slot extraction
- [ ] Conditions, drugs, labs + comparators + units, time windows, negation (NegEx-style)
- [ ] Unit suite with hundreds of cases

CP16 - Parsing accuracy
- [ ] Labeling target reached (75-100; expand only if needed)
- [ ] F1 by type; slot P/R; negation accuracy; error analysis
- [ ] ADRs 011-012

CP17 - Matching
- [ ] Profile extractor (reuses concept matcher)
- [ ] satisfied/violated/unknown evaluation; confidence buckets
- [ ] Wording rules + tests
- [ ] Matching evaluation + exclusion tradeoff curve

CP18 - Explanations + UI (M4)
- [ ] Ranking score waterfall
- [ ] Eligibility criterion explanations
- [ ] Trial detail + match views in the frontend
- [ ] Milestone: measured accuracy + visible explanations

### Phase E - Learning and release engineering (CP19-CP22)

CP19 - Reranker
- [ ] Feature set + label policy (ADR 013)
- [ ] LightGBM LambdaMART, topic-level CV
- [ ] Export + Rust tree evaluator; feature and prediction parity tests

CP20 - Release gates
- [ ] Relevance/eligibility/latency/size gates active
- [ ] Demonstrated blocked harmful change
- [ ] Staging to production promotion path

CP21 - Hardening
- [ ] Observability (Prometheus/Grafana), alerts, runbooks
- [ ] Fuzzing campaign; corruption tests
- [ ] Security scans (cargo audit, pip-audit, npm audit, Trivy)
- [ ] Privacy tests (no profile text in logs/caches/disk)

CP22 - Feature freeze (M5)
- [ ] Stretch only if everything is green; otherwise polish
- [ ] Milestone: gates proven, rollback proven, privacy green

### Phase F - Proof and polish (CP23-CP26)

CP23 - Final benchmarks
- [ ] Full methodology, multiple runs, raw data, charts
- [ ] "Where TrialScope loses"

CP24 - Documentation
- [ ] README headline numbers; ADRs; benchmark pages
- [ ] Safety/limitations pages; reproduction guide

CP25 - Demo and polish
- [ ] Demo video (2-3 min); screenshots
- [ ] Accessibility pass; final UI polish

CP26 - Release (M6)
- [ ] Cost review; live vs static fallback decision
- [ ] Final deploy; tag v1.0
- [ ] Disk report under 16GB

## 5. Gates

Pre-registered in docs/checkpoints.md. Summary: correctness (zero mismatches),
relevance (<=2% fixture drop; within 5% of Lucene per collection), eligibility
(type F1 >= 0.60, slot F1 >= 0.50, false exclusion <= 10%), latency (p95 40ms
search / 300ms match, <=20% stage regression), size (<=5% per change), storage
(CI 15GB, hard cap 16GB), privacy, safety wording.

Changing a gate: raise freely; lowering requires a note with old value, new
value and reason.

## 6. Storage ledger (hard caps, 16GB total)

Raw registry 3GB | parsed store 2GB | index variants 2GB | judged collections
2GB | Lucene baselines 1.5GB | models/ontologies/fixtures 1.5GB | toolchains
2GB | WSL2 + Docker vdisks 2GB. Total 16GB. CI check at 15GB.

The cap includes WSL2 and Docker virtual disk files and does not grow.

## 7. Decision register

| ID | Decision | Value |
|----|----------|-------|
| D1 | Core language | Rust |
| D2 | Eligibility parser | Python at build time; port only if profiling matters |
| D3 | PubMed corpus | Off |
| D4 | Cloud design | Option A/B at CP10 after memory measurement |
| D5 | Domain | CloudFront default |
| D6 | Sharding | Off |
| D7 | Positions | Title, summary, eligibility; others by measurement |
| D8 | Ontologies | MeSH, RxNorm, ICD only |
| D9 | Labeled trials | 75-100 first; 150-200 only if needed |
| D10 | Project name | browsPriv (working name) |
| D11 | Storage cap | 16GB total including WSL/Docker vdisks |
| D12 | Quality gates | Pre-registered in checkpoints.md |
| D13 | Repo location | WSL2: /root/projects/trialscope |
| D14 | Subagent model | subq/subq-savant-1.4#max (opencode.json) |

## 8. Top risks and triggers

| Risk | Trigger to watch | Mitigation |
|------|------------------|------------|
| TREC data unavailable | CP2 | BEIR medical + hand-labeled set; reduce claim |
| Labeling too slow | CP14 | 75-100 trials, pre-annotation, kappa subset |
| Storage over cap | Every CP | Ledger + disk report + vdisk compaction |
| Memory > 1GB instance | CP10 | Option B or static fallback |
| Credits expire | CP10/CP12 | Cost plan in budget.md; static fallback |
| Eligibility accuracy low | CP16 | Rule-first, explicit unknown, cut learned tagger |
| Gate goalpost-moving | Any | Pre-registered numbers; lowering needs a note |

## 9. Working agreements

- Repo: /root/projects/trialscope (WSL2 Ubuntu). No work under /mnt/c.
- Checkpoints are sequential; no dates anywhere. A checkpoint closes only with
  its exit evidence committed.
- Every non-trivial change: tests, measurement, and a note in the checkpoint log.
- Safety wording is tested, not assumed.
- The registry and the clinician are the authority; the product never claims
  eligibility.
- Subagents in this project run on subq/subq-savant-1.4#max.

## 10. Open items needing user input

- [ ] AWS account type, credits and end date (CP1, from the console)
- [ ] TREC collection access path (CP2)
- [ ] Internship agreement terms (CP1)
- [ ] GATE 2027 dates (pace only; no longer structural)
- [ ] Project name and domain (D10)
- [ ] Approval to install WSL toolchain packages (python3, jq, file, build-essential, Java, Node)
