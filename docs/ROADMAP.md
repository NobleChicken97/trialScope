# TrialScope roadmap

Ordered work programme. No calendar dates: the order is the plan, and each wave
ends with a verification gate that must pass before the next wave starts. Item
ids (A1, B3, ...) refer to [docs/research/EXPANSION-CATALOG.md](research/EXPANSION-CATALOG.md);
wave notes explain why the order is what it is.

Companion documents: [checkpoints.md](checkpoints.md) (gates),
[research/AUDIT.md](research/AUDIT.md) (what is weak today),
[PRD.md](PRD.md) (the original product spec).

## Progress (updated as items land)

| Item | Status | Evidence |
|---|---|---|
| T1 design foundation | **DONE** | 143 web tests, 44 contrast checks |
| T2 header/nav/hero/schematic | **DONE** | 163 web tests, browser-verified at 3 widths |
| 0.1 TREC acquisition | **DONE** | 5 collections; trec-ct-2021 corpus 375,580 docs; 35,832 + 40,203 qrels |
| 0.3 TREC evaluation | in progress | first on-task run under way |
| 0.5.1 parser v2 deployed | **DONE** | PARSER_VERSION 2.0.0, unstructured 39.8% -> 11.8%, live confidences 0.92/0.98 |
| 0.5.6 docs truth pass | **DONE** | claims check 30/30, ADRs 015/017 fixed, Cargo comment corrected |
| 1.1 significance tooling | **DONE** | 29 tests; nfcorpus delta -0.0126 [-0.024,-0.003], p=0.0026 |
| 0.5.4 security hardening | in progress | Terraform plan pending approval |

The table above records the state when the waves were written. The
[2026-12-12 re-evaluation](#status-re-evaluation-2026-12-12) below supersedes it
where the two disagree.

## Status re-evaluation (2026-12-12)

The engineering waves remain the plan, but the progress table predates the
December work. Evidence-backed state:

| Track | State | Evidence |
|---|---|---|
| Design T1-T8 | **DONE** | 257 web tests, browser and axe checks, commits `db62044` and earlier |
| Wave 0.3 TREC evaluation | **DONE** | TREC CT 2021 nDCG@10 0.4349 vs Lucene 0.3644, +0.0706 [0.027, 0.115], p=0.0024 (`README.md`) |
| Serving scale (stages 0-4) | **PARTIAL** | short queries meet the 40 ms p95 target; long queries p95 95.1-120.2 ms at 615,411 studies, meeting the interim 150 ms class target but not the 40 ms stretch (`docs/logs/CP-SERVING.md`, `docs/benchmarks/latency-targets.md`) |
| Eligibility success bar | **MET** | F1 0.1710, false exclusion 4.54% (bar 0.15 / 5%) (`docs/benchmarks/eligibility-trec-pm.md`) |
| 0.5.2 one scorer | **DONE** | duplicate retriever deleted, segment index in the engine (commit `3132e3f`) |
| 0.5.4 security hardening | **DONE** | `docs/logs/CP12-SECURITY-APPLIED.md` |
| Growth track | **STARTED** | [docs/growth/GROWTH-PLAN.md](growth/GROWTH-PLAN.md) |

Two decisions follow from this:

1. **Full-registry serving is no longer a launch blocker.** The deployed demo
   (9,000 studies) serves p50 0.3-4.1 ms and p95 8.0 ms; the long-query gap is
   real engineering debt, not a reason to keep the product unseen. Keep it as
   the next engineering item, and only fund the ~2 GB instance when usage
   evidence justifies it.
2. **Growth runs in parallel.** The first audience is technical (search and NLP
   builders, research staff), because the differentiator is measured
   transparency. Patient-facing acquisition waits for a named reviewer, an
   editorial policy and reviewed content; see the YMYL guardrails in the growth
   plan.

## Court re-evaluation (2026-12-13)

A six-juror trial on "full-registry latency as the next major investment"
returned **GUILTY, 6-0**. The diagnosis is sound; the case asked for a cycle
before it had evidence. The full verdict and vote table:
[docs/research/COURT-FULL-REGISTRY-2026-12-13.md](research/COURT-FULL-REGISTRY-2026-12-13.md).

Conditions for acquittal:

1. Measure real query shapes (length buckets, no query text) and publish the
   share of long natural-language searches, with abandonment evidence.
2. Price the full-registry deploy: one named instance, its monthly cost, and
   whether it fits the ~10 USD/month alarm.
3. Rewrite the latency claim around per-class targets, stating the measured
   long-query miss instead of a single 40 ms promise.

Plan change: **product/growth/measurement is the next major wave.** Full
registry serving stays a measured, evidence-triggered option, not the default
next cycle. The long-query research report is an input to that later decision.
This supersedes the "serving scale first" choice of 2026-12-11.

## Phase decision (court-ordered, 2026-12-11)

A court trial on "which failing claim to fix next" returned a hung jury (3-3)
whose substance was nonetheless clear: three jurors independently named serving
scale as the only *executable* arm, and the judge refused the case until three
things were named. All three are now named:

- **Objective the phase serves:** make the published claims true. The README
  states a 40 ms p95 target and a full-registry claim that measures 2,876 ms;
  until those agree, every other number is undermined.
- **Eligibility success bar** (so "fixed" is decidable): **F1 >= 0.15 on
  TREC-PM 2019 with false exclusion <= 5%**. Current: 0.0755 with 0.41%. The
  disease-gate variant reached 0.153 but lost 31.6% of eligible trials, so the
  bar is deliberately between the two and keeps the safety constraint.
- **The choice:** serving scale first. It has a known cause, a hard target, an
  implementation already in the engine behind a 100,000-query differential, and
  a 2-3 week scope. Eligibility is queued behind it with its bar defined.

Plan of record: docs/research/SERVING-ARCHITECTURE.md (design (a): a
PostingsSource trait implemented by InMemoryIndex and a new SegmentIndex, BM25F
Block-Max WAND in the engine, exact global DfCache, server's duplicate retriever
deleted). Gate: short-class p95 <= 40 ms and long-class p95 <= 150 ms interim
at 615k (the 40 ms stretch stays unmet and public), served==evaluated parity
green, the 100k differential green, index format unchanged.

## Principles

1. **Measure before claiming.** A wave that adds a capability is not done until
   its claim has a number from a command in the repo.
2. **Ordering follows dependencies, not enthusiasm.** Judged data first, then
   statistics, then improvements that need both to be provable.
3. **Every wave ends green.** Tests, lint, type-check, storage and CI all pass
   before the next wave begins; the tree is pushed at each wave boundary.
4. **Honest regressions are results.** If an item fails to improve the metric,
   it is documented as a negative result and either kept behind a default-off
   flag or reverted.

## Design track (runs in parallel with Waves 0-2)

The graphical redesign is independent of the retrieval work and proceeds in its
own sequence so the product looks like the ambition.

| Step | Scope | Exit criterion |
|---|---|---|
| T1 | Tokens, type, dark/light themes, base layer, ThemeToggle, rename to TrialScope | Contrast test green in both themes; app renders in both |
| T2 | Header, nav, hero with the numerical claim + schematic, footer | Lighthouse a11y >= 95; hero fits one viewport |
| T3 | Search page: editorial result cards, filter rail, stat strip | Visual review; axe green; p95 unchanged |
| T4 | Trial detail with the eligibility schematic (criteria strip, confidence markers) | All criteria render beside source spans |
| T5 | Match page: profile form, extracted-field editor, grouped verdict panels | Verdict panels colour-independent and axe green |
| T6 | About + stats: benchmark table, architecture diagram, latency strip | Numbers match the benchmark docs |
| T7 | Responsive (360/768/1280), motion, performance pass | CLS < 0.1, no layout break at 360px |

## Wave 0 - Unblock the evidence

*Why first:* everything downstream is unprovable without on-task judged data and
a corpus at real scale. Both were believed blocked; both are not.

| # | Item | Verification | Exit |
|---|---|---|---|
| 0.1 | A1 acquire TREC CT 2021/2022 + trec-pm 2017/2018/2019 with qrels | `python scripts/fetch_trec.py`, counts recorded | Collections on disk, qrels present |
| 0.2 | C1 full-registry ingest (615,197 studies) | ingest manifest: record count 615k; store size; build time; peak RSS | Index built at full scale, deterministic rerun |
| 0.3 | A1 evaluate our engine vs Lucene on the TREC collections | nDCG@10/@100, MRR, recall@100 per collection, per-system | Table committed with baselines and our numbers |
| 0.4 | Correct every stale claim in limitations/about/README | Claim audit re-run, zero OVERSTATED claims | Docs match measured reality |

**Gate 0:** full-registry index serves under the memory budget; TREC numbers
exist for our engine and Lucene on the same data.

## Wave 0.5 - Credibility sprint (added after the independent audit)

*Why:* [research/AUDIT.md](research/AUDIT.md) found that the claims a skeptical
reviewer checks first are the weakest points. These come before any new feature,
because adding features on top of a duplicated scorer and a decorative gate
multiplies the problem instead of fixing it.

| # | Item | Audit debt | Verification | Exit |
|---|---|---|---|---|
| 0.5.1 | Deploy parser v2 rules; bump `PARSER_VERSION` to 2.0.0; regenerate the rules store | #1 | new manifest, deployed endpoint returns v2 confidences and `labs` | Live match uses v2 |
| 0.5.2 | One scorer, not two: move a segment-backed index into the engine, delete the server's duplicate, add an HTTP-level relevance test | #4 | offline nDCG equals HTTP nDCG on the judged fixture | One ranking implementation |
| 0.5.3 | Make the gates real: commit a small parsed store so size/smoke/eligibility gates run, fail-closed eligibility | #3 | CI run shows zero SKIPs on the gate steps | No decorative gates |
| 0.5.4 | Close the origin: 8080 restricted to the CloudFront prefix list, `/metrics` behind the admin token, security headers, token from SSM | #2 | port scan from outside fails; headers present | API not open to the world |
| 0.5.5 | Artifact durability: S3 versioning + lifecycle, store SHA-256 and full config in the index manifest, restore drill | #6 | restore from S3 alone succeeds | Reproducible from artifacts |
| 0.5.6 | Truth pass on docs: regenerate limitations/about from measurements, fix ADR 015/017, the Cargo SIMD comment, prometheus note, compose default | #7 | `claims_check.py` plus a manual re-read | No contradicted statement |
| 0.5.7 | Operational edges: SIGTERM handling, preload the concept dictionary, explicit body limit, generic 500s, dedupe fix | #10 | tests for each | Batch closed |

**Gate 0.5:** the audit's D-graded areas (eligibility evidence, infrastructure)
are at least C, and no gate step skips in CI.

## Wave 1 - Statistical rigour

*Why before optimising:* you cannot claim an improvement without confidence
intervals and a multiplicity story.

| # | Item | Verification | Exit |
|---|---|---|---|
| 1.1 | G2 paired bootstrap CIs, permutation test, multiplicity correction | unit tests on synthetic distributions; method documented | Every metric in the benchmark pages carries a CI |
| 1.2 | G3 experiment registry + ablation matrix runner | one command reruns all ablations, outputs a matrix | Matrix committed, reproducible |
| 1.3 | G1 pooling + qrels for eligibility on our own corpus | pool depth, judge agreement, qrels file format | Eligibility qrels exist with documented provenance |
| 1.4 | B1 hand-labelled criterion gold set (annotation package + LLM pre-annotation + a human pass) | kappa on the double-labelled subset | Gold set committed, kappa reported |

**Gate 1:** every headline number has a confidence interval; the eligibility
claim rests on qrels, not on LLM-proxy labels.

## Wave 2 - Retrieval science

Each item is measured against the Wave 0/1 harness, one variable at a time.

| # | Item | Verification | Exit |
|---|---|---|---|
| 2.1 | A2 BM25F field-weight + k1/b optimisation with significance | paired bootstrap vs baseline | Improvement or a documented negative |
| 2.2 | A7 structure-aware ranking features (phase, status, recency, enrollment) | ablation, one feature group at a time | Feature table with per-feature deltas |
| 2.3 | A5 hybrid fusion (lexical + dense) with a crossover curve | nDCG vs query length/type; latency curve | Crossover point identified and documented |
| 2.4 | A4 dense bi-encoder first stage + HNSW | recall@100 vs exact, build time, RSS | recall/latency budget met or documented |
| 2.5 | A3 learned sparse retrieval on our own inverted index | nDCG + index size + decode cost | Size/quality tradeoff table |
| 2.6 | A6 distilled cross-encoder reranker | nDCG gain vs p95 latency budget | Gain per millisecond, CPU only |

**Gate 2:** the best configuration is chosen by measured quality per
millisecond, not by novelty; losers are recorded.

## Wave 3 - Eligibility depth

| # | Item | Verification | Exit |
|---|---|---|---|
| 3.1 | B2 learned criterion tagger replacing the rule cascade | macro F1 on the gold set vs rules | Tagger ships only if it beats rules with a CI |
| 3.2 | B3 biomedical NER + assertion detection in the parser | slot P/R vs gold; negation accuracy | Measured gain in slot extraction |
| 3.3 | B6 temporal and numeric reasoning ("within 6 months", ranges, ULN) | test suite of 200+ hand-written cases | Pass rate on the numeric/temporal slice |
| 3.4 | B7 unknown budget as a product metric | calibration curve of verdicts vs qrels | Verdict calibration reported |
| 3.5 | B5 criterion-to-OMOP concept normalisation | mapping precision on a sampled set | Mapping table + precision figure |
| 3.6 | B4 LLM adjudicator with structured output, cost cap, calibration | agreement vs gold, cost per 1k criteria, latency | Cost and agreement documented; off by default |

**Gate 3:** eligibility verdicts are calibrated; false-exclusion rate is
measured on trec-pm judgments and stays inside the pre-registered bound.

## Wave 4 - Scale and infrastructure

| # | Item | Verification | Exit |
|---|---|---|---|
| 4.1 | C4 memory/disk engineering (columnar document store, vector quantisation) | RSS and disk at 615k studies | Server under budget at full scale |
| 4.2 | C2 incremental streaming index update without full rebuild | refresh run: time, correctness, no downtime | Refresh under a target time with zero failed requests |
| 4.3 | C3 sharded index with scatter-gather | tail latency, correctness vs single node | Justified by a measurement or rejected |
| 4.4 | C5 multi-registry federation (e.g. EU CTR, WHO ICTRP) | schema mapping, dedupe rate | Only if a second registry is genuinely available |

**Gate 4:** the deployed instance serves the full registry within the memory and
latency budgets, or the shortfall is documented with numbers.

## Wave 5 - Product surface

| # | Item | Verification | Exit |
|---|---|---|---|
| 5.1 | D4 typo tolerance and spelling correction | nDCG effect, correction examples | No regression on clean queries |
| 5.2 | D3 site/geographic search with travel-distance ranking | geo query tests, latency | Distance ranking works on the locations we store |
| 5.3 | D2 trial comparison + printable eligibility report | print stylesheet, a11y | Report renders for N trials |
| 5.4 | D1 saved searches, alerts and a change feed | end-to-end test on the refresh job | Alert fires on a registry change |

## Wave 6 - Engineering quality

| # | Item | Verification | Exit |
|---|---|---|---|
| 6.1 | E1 mutation testing on engine + eligibility | mutation score per crate | Score reported, survivors triaged |
| 6.2 | E2 continuous fuzzing with a persisted corpus | fuzz hours, crashes found | Zero crashes in a sustained run |
| 6.3 | E3 OpenTelemetry tracing, SLOs, error budget | trace of a request end to end; SLO dashboard | SLO defined and measured |
| 6.4 | E4 SBOM, provenance, signed releases | SBOM artifact, signature verification | Release artifacts verifiable |

## Wave 7 - Integrations

| # | Item | Verification | Exit |
|---|---|---|---|
| 7.1 | F1 PubMed / Europe PMC evidence panel per trial | link-out, licensing respected | Panel renders identifiers only |
| 7.2 | F4 results-section ingestion and results-aware search | results recall, nDCG effect | Measured effect documented |
| 7.3 | F2 FHIR ResearchStudy export | validator pass on a sample | Schema-valid output |
| 7.4 | F3 OMOP CDM cohort import for matching | concept mapping accuracy | Cohort import tested |

## Wave 8 - Close-out

| # | Item | Verification | Exit |
|---|---|---|---|
| 8.1 | G4 clinician review package (protocol + case sample) | package completeness | Ready to hand to a reviewer |
| 8.2 | G5 reproducibility package + archived release | fresh-clone rebuild from docs only | Rebuild succeeds from the published instructions |
| 8.3 | Final benchmark volume, "where we lose", v2.0 tag | all gates green | Tagged, pushed, deployed |

## Wave G - Growth (parallel from 2026-12-12)

*Why parallel:* the product is live and the demo is fast, but there is no
acquisition surface and no measurement. These items create the evidence that
decides whether full-registry serving and patient-facing content are worth
their cost. Full rationale, audiences, events and guardrails:
[docs/growth/GROWTH-PLAN.md](growth/GROWTH-PLAN.md).

| # | Item | Verification | Exit |
|---|---|---|---|
| G0 | Storefront: TrialScope identity in the README, live link, screenshot, Search Console/Bing verification | claimed numbers still trace; sitemap accepted | Site and README tell one story |
| G1 | Shareable loop: query/filter state in the URL, copy-link on trial and results, printable eligibility summary with safety text, local saved searches | a shared link reproduces the same state; no profile text in the URL | Share and return are measurable |
| G2 | Trust content: `/method` plus a reviewed guide to reading eligibility criteria; condition pages only after clinical review | named author, date, sources, disclaimer on every page | Indexable pages pass a safety read |
| G3 | Launch to the technical audience: Show HN, GitHub, LinkedIn, newsletters, directories; demo video and screenshots | first 100 external sessions and 10 substantive feedback items | Three misunderstood things are known |
| G4 | Retention and scale decision: five interviews; alerts only if demand is real; full-registry go/no-go | written decision with usage evidence | Decision recorded, not assumed |

**Gate G:** every growth action either produces measured evidence or is
reversible without touching user data. No patient-data collection, no medical
claims, no external posting without owner approval.

## Standing obligations (every wave)

- Push at each wave boundary; watch CI and fix any red before continuing.
- Keep the disk report green (`scripts/disk_check.sh`).
- Update the checkpoint log with real numbers, never estimates.
- Re-run the claim audit when a headline number changes.
- Research the next wave's items before starting it (the catalogue is a living
  document; append new candidates rather than replacing them).

### Concurrency rule (learned the hard way, 2026-12-09)

Heavy data jobs must not overlap on the same path. Two independent jobs
(`trec_to_beir.py` re-converting the corpus and a benchmark reading it) collided
and produced a truncated-file parse error that looked like corruption. Before
launching a job that writes `data/judged/**`, `data/parsed/**` or
`data/indexes/**`, check `pgrep -af` for another writer and wait. Code work in
different crates can run in parallel; data work cannot.

Also: never use `terraform -target` on this stack when the target depends on a
module that carries a replace-on-change resource - it can replace the instance
(as it did on 2026-12-09, docs/logs/CP12-SECURITY-APPLIED.md). Plan the full
graph and read the destroy list.

