# PRD: TrialScope, a clinical trial search and eligibility-matching engine built from scratch

Version 1.1
Owner: Arpan
Duration: 26 checkpoints, sequential gates, no dates (see section 18 and docs/checkpoints.md)
Status: Draft for execution

Note on numbers and facts: every figure in this document is a target or an estimate, not a result, and every statement about dataset sizes, licenses, AWS pricing or free-tier rules comes from general knowledge and must be re-checked against the current official source before you rely on it. Where a decision depends on a fact I could not verify, it is listed in section 24 as something to confirm.

---

## 1. Summary

TrialScope is a search engine over the public ClinicalTrials.gov registry (and optionally PubMed abstracts). You write the indexing and retrieval core yourself: a compressed inverted index, BM25F ranking over structured trial fields, Block-Max WAND retrieval, a learned reranker, and a query server. On top of that sits the part that makes it a product: an eligibility engine that parses the free-text inclusion and exclusion criteria of each trial into structured rules, matches a described patient profile against them, and explains why a trial matched, was excluded, or could not be decided.

The engine is benchmarked against Lucene on real, judged biomedical test collections, so the quality claim is measured on data with human relevance judgments instead of being asserted.

One-sentence pitch: a from-scratch search engine for clinical trials that aims to match or beat Lucene BM25 on judged biomedical collections, retrieves in tens of milliseconds, parses eligibility criteria into checkable rules, and shows its reasoning for every result - with every quality claim measured on judged data and published, including where it loses.

Safety statement: this is an informational and educational project, not a medical device and not medical advice. It never replaces a clinician or the official registry. This is stated on every page of the demo and in the API responses.

## 2. Goals

G1. Build the retrieval core yourself. Lucene, Tantivy and Elasticsearch are baselines only, never in the serving path.
G2. Measure ranking quality on judged collections (TREC Clinical Trials tracks where obtainable, TREC-COVID, NFCorpus, SciFact from BEIR) with standard tools, against Lucene BM25 on identical data.
G3. Build an eligibility parser and matcher with measured accuracy against a hand-labeled sample.
G4. Ship a public demo anyone can use in 30 seconds, with per-result explanations of both ranking and eligibility.
G5. Deploy on AWS using only free-tier-eligible services, with Terraform, Docker and CI/CD, including automatic regression gates on relevance, latency and index size.
G6. Stay under 16GB of local storage for the entire project, including raw data, intermediates, indexes, model files, benchmark baselines, and the WSL2 and Docker virtual disk files.
G7. Produce a repository that reads like a product, with ADRs, benchmark methodology, raw data and a demo video.
G8. Use public data and your own code only, with no connection to any employer's data, systems or tooling.

## 3. Non-goals

- Not a medical device. No diagnosis, no treatment advice, no ranking of treatments.
- No real patient data. The demo accepts only free-text descriptions that users type, never stores them, and warns users not to enter identifying information.
- No attempt to cover all registries worldwide. ClinicalTrials.gov only, English only.
- No accounts, personalization or tracking.
- No generative answers or chat. Any language model use is limited to optional offline labeling help, never in the serving path.
- No GPU use. Everything runs on CPU.
- No use of Lucene, Tantivy, Elasticsearch, OpenSearch or Vespa in the serving path.
- No claim of regulatory compliance (HIPAA, GxP and similar). You may follow good practices, but you do not claim compliance.

## 4. Constraints and assumptions

4.1 Hardware
- 16GB RAM (DDR4-2133), 512GB SSD, Intel i5-10300H (4 cores, 8 threads). The GTX 1650 is unused.
- State the exact hardware in every benchmark.

4.2 Storage budget (hard cap 16GB locally, including WSL and Docker files)
The cap is 16GB total and it includes the WSL2 virtual disk and Docker Desktop image storage. It does not grow beyond 16GB: if a category needs more, evict from another category. Measure at checkpoint 1 and keep the ledger current.

*Amendment 2026-12-09:* the cap is now 40GB (CI gate 38GB). The 16GB figure was set before the machine's free space was measured; the filesystem reports ~951GB free and the virtual disks are sparse, so the cap was blocking work without protecting anything. The decision and its rationale are recorded in docs/checkpoints.md and scripts/disk_report.sh is the single source of truth.

| Category | Hard cap |
|---|---|
| Raw ClinicalTrials.gov bulk download | 3GB (delete or archive to S3 after parsing) |
| Parsed document store (zstd-compressed) | 2GB |
| Index variants | 2GB (one active variant plus one benchmark variant; delete the rest) |
| Judged collections and run files (TREC, BEIR subsets) | 2GB (skip MS MARCO and any corpus over 1GB) |
| Lucene/Pyserini baseline indexes | 1.5GB (kept only while benchmarking, deleted after each run) |
| Models, ontologies (MeSH, RxNorm, ICD subsets), fixtures, build artifacts | 1.5GB |
| Toolchains and build output (Rust target, Python env) | 2GB (one shared CARGO_TARGET_DIR) |
| WSL2 virtual disk and Docker Desktop images | 2GB |
| Total | 16GB |

- Rust target directories and Python environments can balloon; keep one shared target directory and clean regularly.
- A script (scripts/disk_report.sh) prints usage by category - across the Windows side, inside WSL, and the virtual disk files themselves - and CI fails the local check target if the project exceeds 15GB, leaving 1GB of headroom under the hard cap.
- WSL2 and Docker virtual disks grow and do not shrink on their own; compact them periodically (section 4.6).

4.3 AWS and cost
- Account type matters. The older free tier (12 months, with specific monthly allowances such as 750 hours of a t2.micro or t3.micro instance) and the newer credit-based free plan differ in what is allowed. Open Billing, Free Tier in the console at checkpoint 1, write down exactly what your account allows and when it ends, and record it in docs/budget.md.
- Credits expire in February. Any resource that must keep running after that date has to be affordable out of pocket or fall under always-free allowances. Decide this explicitly at checkpoint 10 (section 15.7).
- Avoid services with a known cost trap: EKS, NAT gateways, load balancers, Fargate, idle public IPv4 addresses, large EBS volumes, cross-region data transfer, and CloudWatch logs left unlimited.
- Set a budget alarm and a zero-spend alert on day one.

4.4 Cadence
- There are no dates in this plan. Progress is measured in sequential checkpoints (section 18, docs/checkpoints.md), each ending with a short written log.
- External events (GATE 2027, the internship) slow progress but never reorder or renumber checkpoints.
- If a checkpoint slips, take the time from the next item in the cut list.

4.5 Data and licensing (verify every item)
- ClinicalTrials.gov data is a US government registry made available for public use. Check the site's terms for attribution and use conditions before launch.
- PubMed abstracts: check the NLM terms before redistributing any text. For the demo, show only identifiers, titles and short snippets, and link out. Treat PubMed as optional.
- TREC collections: obtaining the topics, corpus snapshots and relevance judgments may require following the track's access procedure or using a mirror such as ir_datasets. Confirm what is obtainable and its license.
- BEIR datasets: check each dataset's license on its card.
- Terminologies: MeSH is freely available from NLM. RxNorm is available from NLM. ICD-10 variants have their own terms. UMLS and SNOMED CT require a license agreement with restrictions, so the default plan avoids them. If you choose to apply for a UMLS license, record its terms and do not redistribute licensed content.
- Models: check each pretrained model's license (scispaCy, any sentence embedding model, any NER model) before including it.

4.6 Windows development environment
The development machine runs Windows. This PRD was first drafted assuming Linux tooling, so these decisions correct that. Verify each command and setting against current documentation.
- Develop inside WSL2 (Ubuntu), with the repository stored in the WSL Linux filesystem and not under /mnt/c. Cross-filesystem access is slow and breaks file watching. Reasons: the deployment target and CI are Linux, fuzzing and profiling tools are Linux-first, and Pyserini (which needs Java) and some Python packages are easier there.
- Native Windows is fine for editing, running the browser frontend, and building Rust with the MSVC toolchain as a portability check.
- WSL2 resource limits: set memory and processor limits in .wslconfig (for example 8GB of the 16GB), and keep the build RAM target under 4GB.
- Disk: the WSL2 virtual disk file grows and does not shrink on its own, and Docker Desktop keeps images in a virtual disk too. Both count toward the 16GB cap. The disk report must include those virtual disk files (check their sizes from PowerShell) and the plan must compact or shrink them periodically.
- Line endings: add a .gitattributes forcing LF for source, scripts and fixtures. CRLF changes break shell scripts and the checksum-based reproducibility tests.
- Memory mapping: on Windows a memory-mapped file cannot be deleted or overwritten while mapped, unlike on Linux. The index design (a new directory per version plus a pointer file, with old versions deleted only after they are unmapped) avoids this. Test the atomic swap on Linux, which is the deployment target, and treat the native Windows build as a portability test.
- Benchmarks: WSL2 is virtualized and has its own page cache behavior. Label laptop numbers as "WSL2 on Windows, hardware X". Run Lucene in the same environment for fair comparison, and when possible repeat the headline latency run on the Linux deployment instance (short runs, within free-tier hours) and report both.
- Tooling: run cargo-fuzz and any Linux profilers inside WSL2 (perf may need extra setup there, and Windows-native profilers are an alternative). Run Docker Desktop with the WSL2 backend. Exclude the repo and build directories from antivirus scanning to speed up builds, and keep path names short.

## 5. Users and audiences

Primary: recruiters and interviewers who open the demo link and README, including people in healthcare and life-science engineering. They need to understand the project in 30 seconds and verify the numbers.
Secondary: engineers reading the code and benchmark methodology.
Tertiary: students and researchers who might use the public search or the open evaluation tools.
Not a target audience: patients making real medical decisions. The product copy must make this clear without being preachy.

## 6. Scale and corpus

Corpus plan
- Primary: all ClinicalTrials.gov studies available in the bulk download, from a pinned snapshot date (record the exact date). Expect hundreds of thousands of studies.
- Optional secondary: a PubMed abstract subset (for example abstracts linked from trial records, or a topical subset), only if disk and time allow. Default: off.
- Evaluation corpora: the judged collections listed in section 12.

Scale tiers
- Tier 0: a 2k-trial fixture generated from a pinned seed plus a small committed sample, used by CI for fast iteration.
- Tier 1: the full registry snapshot. This is the main and only required scale. It fits well under the storage cap.
- Tier 2 (stretch): registry plus PubMed subset, if size permits and a measured quality gain justifies it.

Unlike a web-scale project, the corpus is small enough that every build, benchmark and baseline can run fully on your laptop. That is a feature: all numbers are reproducible without cloud spending.

## 7. Product scope

### 7.1 Ingestion and normalization (component: ingest)

Inputs
- The ClinicalTrials.gov bulk download in JSON (preferred) or XML. Prefer the bulk file over the API for the full corpus; use the API only for incremental refresh experiments. Pin the snapshot date and checksum.

Processing
1. Stream-parse studies without loading the entire file into memory.
2. Normalize into a single schema (section 11). Keep both raw and normalized representations of key fields.
3. Extract fields: NCT ID, brief title, official title, brief summary, detailed description, conditions, keywords, interventions (type and name), arms, primary and secondary outcomes, eligibility criteria text, structured eligibility fields (minimum age, maximum age, sex, healthy volunteers acceptance), phase, status, study type, locations (country and city only), sponsor class (not for ranking), start and completion dates, last update date, registry-provided MeSH condition and intervention terms and their ancestors where present.
4. Date handling: parse partial dates (month-year) correctly; derive recruiting status and recency features.
5. Status handling: keep all statuses; the search page defaults to showing recruiting trials first via a filter and a ranking feature, never by silently deleting others.
6. Deduplicate: trials are keyed by NCT ID, so exact duplicates are rare. Handle withdrawn or replaced records and near-duplicate protocol families (same sponsor, same title pattern) only as an optional grouping feature, not deletion.
7. Language and quality checks: flag records with empty eligibility text, very short summaries or malformed fields. Report counts, never silently drop.

Outputs
- A compressed document store keyed by sequential doc ID with an NCT-ID lookup table.
- A manifest recording snapshot date, record counts, checksums and parser version.
- A stats report (records per status, phase, condition frequency, missing-field rates).

Quality bar
- Re-running ingestion on the pinned snapshot produces byte-identical outputs.
- A schema validation test covers a hand-built set of tricky records (missing fields, partial dates, unusual characters, very long eligibility text).

### 7.2 Text and concept processing (component: nlp)

Tokenization and analysis
- A biomedical-aware tokenizer: keep hyphenated terms and alphanumerics (for example "HER2-positive", "CD4+", "type 2"), handle Greek letters and units, case-fold with exceptions for known gene and drug abbreviations (decide by measurement).
- Stemming as a switch; compare none, light, and Porter-style on judged data; record results in an ADR.
- Stopwords: default on, with medical exceptions (for example "no", "not" matter in eligibility text; they are handled in the eligibility parser, not dropped there).

Concept normalization
- A dictionary-based concept matcher over MeSH descriptors and entry terms, plus RxNorm drug names, plus ICD-10 chapter and block names for conditions. Build it as an efficient trie or automaton in Rust or an Aho-Corasick-style matcher in Python first.
- Concept expansion at query time: a user searching "heart attack" should also retrieve "myocardial infarction". Expansion uses MeSH entry terms and the tree hierarchy (with weights lower for broader terms), with expansion visible in the explanation panel.
- Abbreviation handling: a curated list of common clinical abbreviations (for example MI, CHF, NSCLC, T2DM) with ambiguity flags.

Evaluation of concept matching
- Hand-label 300 trial condition and eligibility snippets with the correct concepts; report precision and recall of the matcher and of the expansion.

### 7.3 Index builder (component: indexer)

Index structure
- Fields: title (brief and official), summary and description, conditions, keywords and MeSH terms, interventions, outcomes, eligibility text (as free text, separate from the parsed rules), and location text.
- Posting lists: doc ID deltas, term frequencies, positions for the fields where phrase queries are measured to matter (default: title, summary and eligibility text; add more only by measurement).
- Separate structured attribute columns (not inverted lists) for filtering and ranking: age range, sex, status, phase, study type, start date, country set, enrollment count. Store them as columnar arrays indexed by doc ID so filters evaluate in a tight loop.
- Per-field document lengths and averages for BM25F.
- Block layout with skip data and per-block max scores for Block-Max WAND.

Compression progression (each stage measured and written up)
1. Raw fixed-width integers (baseline).
2. Variable-byte.
3. SIMD group varint or Stream VByte-style.
4. SIMD bit-packing per block (PForDelta or SIMD-BP128 style).
5. Elias-Fano for doc IDs (optional comparison).
Report per scheme: bytes per posting, total index size, decode throughput, effect on end-to-end latency. With a registry-sized corpus, absolute index sizes are small; the interesting findings are relative, and that is fine to state honestly.

Construction
- Sort-based, external-memory builder even though the corpus is small, because the technique is what you are demonstrating; keep the memory bound configurable and test with a deliberately small limit.
- Immutable segments with checksums and a manifest (index version). Build is resumable and deterministic.
- The on-disk format is frozen at checkpoint 6; after that, changes require a format version bump.
- Peak RAM during build: target under 4GB.

### 7.4 Query engine and server (components: engine, server)

Engine library (Rust, no network I/O)
- Memory-mapped segment readers.
- Query parser: free text, quoted phrases, minus terms, field filters (condition:, intervention:, phase:, status:, country:), and structured filters supplied as parameters (age, sex, recruiting status).
- Retrieval: exhaustive reference, MaxScore, WAND, Block-Max WAND. Compare them.
- Filter integration: apply structured filters before or during top-k (choose by measurement; document the tradeoff between pre-filtering and post-filtering recall).
- Scoring: BM25F with tuned field weights; a recency and status prior as optional features for the reranker.
- Phrase queries via positions.
- Deterministic tie-breaking by doc ID.

Server (Rust, axum)
- Endpoints: search, explain, match (patient profile against eligibility), trial detail, suggest (stretch), stats, health, metrics, admin (authenticated with a static token from SSM, never public).
- Single-node serving by default. A sharded scatter-gather mode is a stretch, kept only if it earns its place, since the corpus is small enough for one node. Do not add distribution for its own sake; if you build it, justify it with a measurement.
- Caches: query result cache tied to index version.
- Snippet generation: best-window snippets with highlighting, drawn from the field that matched.
- Atomic index version swap and instant rollback.
- Rate limiting, input size limits, timeouts.
- Memory budget: the server must run within a small instance's memory. Target under 700MB resident for Tier 1 so it can run on a 1GB machine. Measure and report RSS, PSS and file-backed (mmap) pages separately after warmup, with the index size stated.

Latency targets (Tier 1, one machine, warm): p50 under 10ms, p95 under 40ms for typical queries without matching; eligibility matching mode targets p95 under 300ms for a profile against the top 200 candidates. These are targets only.

### 7.5 Ranking (component: ranker)

Stage 1: BM25F over fields. Starting weights are guesses; tune on the judged collections by coordinate ascent or grid search with cross-validation across topics, and report before and after.
Stage 2: concept-expanded retrieval. Compare plain, expanded and weighted-expanded queries with ablations.
Stage 3: learned reranker (LightGBM LambdaMART) over the top 100 candidates.
- Features: per-field BM25, concept overlap counts, MeSH ancestor matches, phrase and proximity features, age and sex compatibility (when a profile is given), recruiting status, phase, recency, enrollment size, number of conditions, eligibility parse confidence, and for patient-matching queries, the eligibility match score from section 7.6.
- Training data: TREC Clinical Trials judgments where obtainable (use official topic-level splits or your own cross-validation by topic, never splitting within a topic), supplemented by TREC-COVID, NFCorpus and SciFact for the document-search mode. State clearly that the reranker trained on one collection and evaluated on another is a transfer result.
- Label policy: TREC Clinical Trials graded labels (eligible, excluded, not relevant) are a different scale from BEIR binary relevance. Define the mapping explicitly before mixing them, record it in an ADR, and report transfer results separately from in-domain results.
- Serving: export the model as text, parse and evaluate trees in Rust, verify parity with Python predictions on a test set.
- Feature parity test shared between training and serving.
Stretch: a small distilled cross-encoder on the top 20, CPU-only, only if measured latency and quality justify it.

### 7.6 Eligibility engine (component: eligibility)

This is the differentiating feature. It has two parts: parsing criteria into rules, and matching a profile against them.

Parsing
- Input: the eligibility criteria text, which typically has an inclusion list and an exclusion list in loosely formatted prose and bullets.
- Segment into individual criteria (bullet and sentence splitting with section detection for "Inclusion Criteria" and "Exclusion Criteria", handling the many formatting variants).
- Classify each criterion into types: age, sex, diagnosis or condition, disease stage or severity, prior treatment, current medication, lab value with threshold (for example "creatinine below 1.5 mg/dL"), performance status (ECOG, Karnofsky), pregnancy or contraception, comorbidity, procedure, lifestyle (smoking), consent and logistics, and other.
- Extract structured slots for the types where it is feasible: conditions (with concept IDs), drugs (RxNorm), lab names and comparators and thresholds and units, time windows ("within 6 months"), negation ("no history of").
- Approach: a rule-based and pattern-based extractor first (regex and concept matcher with negation detection in the style of NegEx), measured. Optionally add a small trained classifier for criterion type (CPU, scikit-learn or LightGBM on TF-IDF features) and a CPU-sized sequence tagger only if the rule-based baseline leaves a clear gap and time remains.
- Output a structured rule set per trial: a list of criteria with polarity (inclusion or exclusion), type, slots, a parse confidence, and the original text span. Store as a compact structured column in the document store.
- Unparseable criteria are kept as "unstructured" with their text, never dropped, so the system can say "this criterion could not be checked automatically".

Patient profile model
- A small structured profile: age, sex, conditions, current and past medications, a few lab values, performance status, pregnancy status, and free-text notes. The user can type a short free-text description; a profile extractor reuses the concept matcher to fill the structured profile, and the user can edit the extracted fields before matching (so errors are visible and correctable).
- Profiles are processed in memory only and never logged or stored.

Matching
- Each criterion evaluates to one of: satisfied, violated, unknown. Inclusion criteria that are violated exclude the trial; exclusion criteria that are satisfied exclude the trial; unknown criteria reduce confidence and are listed.
- The result for each trial is one of: likely eligible (no violations, few unknowns), possibly eligible (no violations, many unknowns), likely ineligible (at least one violation), with the exact criteria responsible.
- Matching never says "you are eligible". Wording is always "may be eligible based on the information provided". The explanation lists each criterion, how it was evaluated, and the profile field used.
- Calibration: measure whether "likely eligible" trials are indeed eligible on labeled data (TREC clinical trials judgments distinguish eligible, excluded and not relevant, where available).

Evaluation
- Parsing: hand-label criteria from 75 to 100 trials first (pre-annotated by the rule parser, with 10 percent double-labeled to measure agreement); expand to 150 to 200 only if the error bars demand it. Report segmentation accuracy, type classification F1, slot extraction precision and recall, and negation accuracy. Report errors by type.
- Matching: on TREC patient-to-trial judgments where obtainable, report ranking quality with and without the eligibility signal, and the precision of the "likely ineligible" filter (how often it wrongly excludes a trial judged eligible, since false exclusion is the costly error). Report the tradeoff curve, not one number.

### 7.7 Explainability (component: explain)

For every result, the API can return:
- Ranking explanation: per query term and per field BM25F contributions, expansion terms that matched and their weights, status and recency contributions, reranker score and top features, and a score waterfall.
- Eligibility explanation (in match mode): each criterion, its type, parse confidence, evaluation result, and the profile field used. Unknown criteria are shown in their own group.
- Provenance: registry snapshot date, index version, NCT ID with a link to the official registry entry, last update date.
- Limits: a visible note that the registry entry is the authority and the user should talk to the trial contact and a clinician.

### 7.8 Product layer (component: web)

Frontend (React and TypeScript, static build)
- Search page with filters (status, phase, condition, country, age, sex).
- Results with title, NCT ID, status badge, phase, conditions, snippet with highlights, "why this result" toggle.
- Match mode: a profile form with free-text entry, an editable extracted-fields panel (a table of extracted fields first; richer editor later), and results grouped as likely, possibly and unlikely eligible with expandable criterion-by-criterion explanations.
- Trial detail view with parsed criteria shown beside the original text, parse confidence indicators and a link to the registry.
- Stats panel: records indexed, snapshot date, index version, latency histogram.
- About page: architecture diagram, benchmark summary, limitations, data attribution, takedown and correction contact, the safety statement, and a plain statement that the project is independent and not affiliated with any employer or sponsor.
- Accessibility: keyboard navigation, screen-reader labels, color-independent status indicators, readable contrast.
- Content warning banner on match mode: not medical advice, do not enter identifying information.

Public API
- GET /api/v1/search, POST /api/v1/match, GET /api/v1/trial/{nct_id}, GET /api/v1/stats.
- Rate limited, CORS configured, OpenAPI spec committed.
- Responses include the safety statement field.

## 8. Functional requirements with acceptance criteria

P0 (must ship)

F1. Reproducible build. One command builds the Tier 1 index from the pinned snapshot.
Acceptance: two builds give identical index checksums.

F2. Retrieval correctness. The optimized engine returns exactly the same top-k as the exhaustive reference on at least 1,000 randomized queries on Tier 0.
Acceptance: differential test passes in CI.

F3. Judged evaluation. BM25F quality is measured on TREC-COVID, NFCorpus and SciFact and, where obtainable, TREC Clinical Trials topics, against Lucene via Pyserini with equivalent analysis.
Acceptance: a script produces the benchmark report from raw run files; metrics computed with pytrec_eval or trec_eval.

F4. Concept expansion measured. Ablation table showing the effect of expansion on judged data.
Acceptance: committed results with per-collection numbers.

F5. Eligibility parser and matcher working end to end with measured accuracy on the labeled sample.
Acceptance: accuracy report and error analysis committed.

F6. Explanations for ranking and eligibility on every result; BM25F contributions sum to the score within tolerance.
Acceptance: automated test.

F7. Public HTTPS demo with the safety statement visible, rate limited, and with no storage of profiles.
Acceptance: privacy test confirms no profile text reaches logs, caches or disk.

F8. Immutable index versions with atomic swap and rollback.
Acceptance: swap under continuous load with zero failed requests.

F9. Storage cap respected.
Acceptance: disk report under the 16GB hard cap at all checkpoints, with the CI check passing at 15GB.

P1 (should ship)

F10. Compression progression with measured comparisons.
F11. Block-Max WAND with measured speedup over exhaustive and plain WAND.
F12. Learned reranker with held-out topic evaluation and Rust parity.
F13. CI gates for relevance, latency and size, with a demonstrated blocked bad change.
F14. Phrase queries with positions.
F15. Observability dashboard and alerts.
F16. Filter integration measured (pre versus post filtering).

P2 (stretch, cut in the order in section 17)

F17. PubMed subset as a second corpus.
F18. Learned sequence tagger for eligibility slots.
F19. Distilled cross-encoder reranker.
F20. Sharded scatter-gather mode.
F21. Autocomplete and typo tolerance for medical terms.
F22. Incremental registry refresh job.

## 9. Non-functional requirements and targets

- Correctness: zero mismatches against the exhaustive scorer in 100,000 randomized queries.
- Latency (Tier 1, warm): p50 under 10ms and p95 under 40ms for search; p95 under 300ms for match mode.
- Memory: server resident under 700MB at Tier 1, measured as RSS, PSS and file-backed pages separately.
- Build time: full Tier 1 build in well under an hour on the laptop, ingestion included (excluding download).
- Index size: report as a percent of raw text with and without positions.
- Storage: under 16GB total locally at all times, including WSL2 and Docker virtual disks.
- Quality: gates are pre-registered in docs/checkpoints.md - BM25F within 5 percent of Lucene BM25 per collection on plain BM25 comparisons, with improvements shown from expansion and reranking where they help, and collections where they do not help reported.
- Eligibility: gates are pre-registered in docs/checkpoints.md - criterion type macro-F1 at least 0.60, slot F1 at least 0.50, false-exclusion rate at most 10 percent; report precision, recall and the full tradeoff curve.
- Availability: best effort, health checks, automatic restart; no SLA claim.
- Cost: runs within free tier and your chosen budget; report actual cost.
- Reproducibility: pinned inputs, toolchains and model versions.

## 10. System architecture

Data flow
ClinicalTrials.gov snapshot -> ingest -> normalized document store -> nlp (concepts) -> eligibility parser -> structured rules column -> indexer (segments, attribute columns, manifest) -> index version -> server (engine, ranker, eligibility matcher) -> API -> web.
Offline: judged collections -> evaluation harness -> reranker training -> model file -> loaded by server.

Components and languages
- ingest and nlp prototypes: Python.
- indexer, engine, server, eligibility matcher, reranker evaluator: Rust.
- eligibility parser: Python for development with the final rule extractor ported to Rust only if profiling shows it matters; parsing runs offline at build time, so Python is acceptable.
- ranker training: Python (LightGBM, scikit-learn).
- web: React and TypeScript.
- bench: Python harness, Rust latency tools, results as versioned files.
- infra: Terraform, Dockerfiles, GitHub Actions.

Repository layout (monorepo)
- crates/ (engine, indexer, server, eligibility, tools)
- python/ (ingest, nlp, eligibility_parser, ranker, bench, eval)
- web/
- infra/ (modules and environments)
- docker/
- docs/ (PRD.md, PLAN.md, checkpoints.md, architecture, adr/, benchmarks/, formats.md, runbooks/, api/, safety.md, budget.md)
- data/ (gitignored, fetch scripts)
- fixtures/ (small committed corpora and labeled samples)
- scripts/

Design principles
- The engine library is deterministic and does no network I/O.
- All build outputs are versioned, checksummed artifacts.
- Immutable data plus a pointer gives atomic releases.
- The eligibility parser is conservative: when unsure, say unknown.
- Every parameter affecting results lives in config recorded in the index manifest.

## 11. Data formats (specify in docs/formats.md by checkpoint 3)

- Trial record schema (normalized): NCT ID, titles, summary, description, conditions, keywords, interventions, arms, outcomes, structured eligibility fields, eligibility text, parsed criteria (list of objects: id, polarity, type, slots, confidence, text span), phase, status, dates, countries, enrollment, registry MeSH terms, snapshot date, content hash.
- Attribute columns: fixed-width arrays by doc ID for age min and max (in days), sex code, status code, phase code, start date, enrollment.
- Segment layout: header (magic, version, checksum), term dictionary, posting blocks, block metadata, field length tables, optional positions, footer.
- Versioned formats with refusal to open unknown versions; little-endian; documented alignment.

## 12. Evaluation method

Principle: report separate claims on separate data, with standard tools and honest baselines.

Claim A: document retrieval quality
- Collections: TREC-COVID, NFCorpus and SciFact (BEIR), and the clinical trials collections where obtainable (TREC Clinical Trials track topics and judgments for the relevant years, and the earlier clinical-trial retrieval test collections from the research literature, subject to availability and license; confirm at checkpoint 2 which ones you can legally and practically obtain).
- Metrics: nDCG@10, MRR@10, recall@100, computed with pytrec_eval or trec_eval.
- Baselines: Lucene BM25 via Pyserini with equivalent analysis; your plain BM25; your BM25F; with expansion; with reranker.
- Protocol: cross-validation by topic for anything that is tuned or trained; never tune on the test topics; report the variance across folds and confidence intervals for every tuned number.

Claim B: latency and resource use
- Query set: the topics and queries from the judged collections plus generated queries from trial titles and conditions, with the length distribution documented.
- Run on the Tier 1 index on your laptop against Lucene on the same documents. Report p50, p95, p99, QPS, memory (RSS, PSS, file-backed pages separately) and index size, cold and warm separately, with multiple runs and raw latencies published.
- Use open-loop load generation to avoid coordinated omission.

Claim C: eligibility
- Parsing accuracy on hand-labeled criteria.
- Matching quality on patient-to-trial judgments where obtainable, with the tradeoff curve for the exclusion filter.
- A small informal qualitative check with 20 synthetic patient profiles that you write yourself, clearly labeled as informal.

Rules
- Same machine, same data, same queries, same warmup.
- Publish software versions, JVM flags and Rust build flags.
- Publish a section titled "Where TrialScope loses", including collections where Lucene wins or where expansion hurts.
- Note unavoidable caveats: the 2021 to 2023 TREC collections used different registry snapshots, so match each collection to its own corpus snapshot when evaluating, and use the current snapshot only for the demo and latency claims.

## 13. Verification strategy

- Unit tests per module.
- Property tests: posting list round-trips, block boundaries, dictionary lookups, query parser round-trips, date parsing, age arithmetic.
- Differential testing: pruned retrievers versus exhaustive scoring on randomized corpora and queries, including filters.
- Lucene cross-check on small shared corpora for plain BM25.
- Eligibility tests: a unit suite of hand-written criteria strings with expected parses (hundreds of cases covering negation, thresholds, units, time windows, ranges, abbreviations), a metamorphic test (reordering criteria does not change the result; adding an irrelevant satisfied inclusion does not change it), and a regression set from labeled data.
- Safety tests: confirm that the match output never uses definitive wording; confirm the safety statement is present in every API response and page; confirm no profile text appears in logs.
- Reranker parity: Rust versus Python features and predictions.
- Fuzzing: segment reader, query parser, eligibility rule deserializer, HTTP handling.
- Corruption tests: flipped bits are caught by checksums.
- Load tests with latency histograms; shard failure tests only if sharding ships.
- End-to-end test on the Tier 0 fixture in CI.
- Reproducibility test: identical checksums from two builds.
- Unsafe code isolated, documented, covered by Miri where applicable.

## 14. Safety, privacy, legal and ethics

- Medical disclaimer: visible, specific and in plain language; not a medical device; no treatment advice; the registry and the trial contact are authoritative.
- Wording rules: never "you are eligible"; use "may be eligible based on the information you provided". Never rank or recommend treatments.
- Privacy: patient profiles exist only in memory during a request; no profile text in logs, analytics, caches or error reports; warn users not to enter names or identifiers; no cookies beyond functional; no IP storage (or a salted rotating hash for rate limiting); a short privacy page.
- Errors that matter: false exclusion (telling someone a trial is unlikely when it could fit) is worse than a false inclusion. Tune toward showing "possibly eligible" with explicit unknowns over silent exclusion, and report the exclusion error rate openly.
- Bias and coverage: trial records under-represent some populations and conditions; the registry mix is skewed to the US and Europe. State this in the limitations page. Do not claim fairness properties you did not measure.
- Employer separation: this is an independent personal project built on public data. Read your internship agreement about outside projects and IP before publishing anything related to your employer's industry, and ask HR or your manager if unsure. Do not use any employer data, code, terminology lists, tool names or screenshots. The About page states that the project is independent and not affiliated with any company or sponsor. Do not give sponsor-specific treatment in ranking.
- Attribution: ClinicalTrials.gov, each dataset, each ontology and each model, in an ATTRIBUTION file, with licenses recorded.
- Correction and takedown: a contact address and a documented process; registry data should be refreshed so withdrawn or corrected records disappear.
- Security: input size caps, timeouts, rate limits, no regex from user input without safeguards, admin endpoints authenticated and not public, secrets in SSM Parameter Store or Secrets Manager, pinned dependencies, cargo audit, pip-audit, npm audit, container scanning, pre-commit secret scanning.

## 15. Deployment, automation and CI/CD

15.1 Docker
- Multi-stage builds for server and frontend, small non-root images, pinned digests; docker-compose for local development with Prometheus and Grafana.

15.2 AWS architecture (free-tier eligible by design; verify against your account's rules)
- Static frontend: S3 plus CloudFront.
- API: choose one of two designs after measuring Tier 1 memory at checkpoint 10.
  Option A: one always-on small instance (t3.micro or whichever eligible type your account lists), running the Rust server with the index on the instance's EBS volume; the index must fit comfortably within memory plus page cache, and EBS size stays within the free allowance. Cost after the free period is a decision for you, written in docs/budget.md.
  Option B: Lambda with the index inside a container image or fetched to ephemeral storage on cold start; evaluate cold-start time and ephemeral storage cost before choosing; likely worse latency but zero cost when idle.
- DNS and TLS: Route53 and ACM if you use a custom domain (a hosted zone has a small monthly cost; weigh against using the default CloudFront domain).
- Access: SSM Session Manager, no public SSH; least-privilege IAM; GitHub Actions authenticates with OIDC, not long-lived keys.
- Avoid EKS, NAT gateways, load balancers, Fargate and idle public IPv4 addresses.
- Logs: CloudWatch with short retention and log-size limits.
- Budget alarm, zero-spend alert, and a monthly cost review.

15.3 Terraform
- Modules for storage, compute, CDN and monitoring; staging and production environments (staging may be a short-lived stack to save cost); remote state in S3 with locking; plan on pull request, apply on merge with approval; tags on everything; a teardown script.

15.4 Pipeline from data to published index
- Stages: fetch snapshot, parse, nlp, eligibility parsing, index build, validate, publish.
- Each stage reads and writes versioned artifacts and records a manifest.
- Validation: checksum, counts, expected queries against known results, a relevance spot check on a small judged fixture.
- Publish: upload the index version to S3, flip the version pointer on staging, smoke test, promote.
- Since the index is small, building in CI is possible. Do a full build in a scheduled job, not on every pull request.

15.5 GitHub Actions
- Pull request: format and lint (rustfmt, clippy, ruff, eslint), unit, property and differential tests, eligibility unit suite, Python tests, frontend build and tests, Docker build, Trivy scan, terraform fmt, validate and plan, dependency audits.
- Relevance gate: build the fixture index, evaluate on a small judged fixture (a trimmed NFCorpus or SciFact subset plus a small labeled clinical sample), fail on an nDCG drop beyond the pre-registered threshold.
- Eligibility gate: fail if criterion-type F1 or slot F1 on the labeled fixture drops below the pre-registered floor.
- Latency gate: relative comparison against a baseline job on the same runner.
- Size gate: fail if the fixture index size grows beyond the pre-registered threshold.
- Main branch: build images, push to ECR (watch ECR storage allowance; prune old images), deploy to staging, smoke test, promote after approval.
- Nightly: full rebuild on the fixture, full evaluation, fuzzing for a fixed time budget; failures open an issue.
- Demonstration: keep a branch with an intentionally harmful change (for example a broken field weight or a negation bug) and a CI run showing the gate blocking it; link it in the README.

15.6 Observability
- Prometheus metrics: request rate, stage latencies (parse, retrieve, rerank, eligibility, snippet), cache hit rate, index version, resident memory, errors, rate-limit hits.
- Grafana dashboards: overview, latency breakdown, release history. Use a local stack for development; for the deployed instance, keep the monitoring footprint tiny (a metrics endpoint plus a small scheduled export), since a full monitoring stack will not fit a 1GB instance.
- Structured logs with request IDs and explicit redaction of any user text.
- Alerts: error rate, p95, disk, certificate expiry, budget.
- Runbooks: deploy, rollback, rebuild, refresh the snapshot, rotate secrets.

15.7 Cost plan after February
- Before February: use credits for staging and early deployment tests, and finish all load testing and benchmarking on your laptop rather than in the cloud.
- After credits expire: either run within what your account still allows, accept a small monthly cost for Option A, or switch to a static fallback. Write the chosen option and the monthly figure in docs/budget.md at checkpoint 10.
- Static fallback: if the live API becomes too costly, publish a static site with precomputed results for a set of example queries and profiles, plus a recorded demo video and the full reproduction instructions. The project value does not depend on keeping a server online forever.

## 16. Risks and mitigations

R1. TREC data access and licensing. Mitigation: confirm at checkpoint 2 which collections you can obtain; fall back to BEIR medical collections and a small hand-labeled clinical set if needed, and reduce the clinical-trial claim accordingly. Do not claim results on collections you did not run.
R2. Eligibility parsing difficulty. Free-text criteria are messy. Mitigation: conservative design with an explicit unknown state, measured baseline first, learned models only where a gap is shown, and a cut list.
R3. Label cost. Hand-labeling is slow. Mitigation: label 75 to 100 trials first with parser pre-annotation and 10 percent double-labeling; expand only if error bars demand it.
R4. Overclaiming medical value. Mitigation: wording rules, safety statement, limitations page, and measured error rates including false exclusions.
R5. Schedule collision with GATE and the internship. Mitigation: checkpoints are sequential and not time-bound; a freeze checkpoint and a cut list absorb slowdowns. The core retrieval work front-loads while the corpus is simple.
R6. Free-tier limits and post-February cost. Mitigation: section 15.7, a decision at checkpoint 10, the static fallback.
R7. Memory on a 1GB instance. Mitigation: measure early, mmap, small index, possible fallback to Lambda or a static demo.
R8. Storage cap exceeded by build artifacts or virtual disks. Mitigation: 16GB ledger with per-category hard caps, disk report covering WSL and Docker vdisks, cleanup scripts, one shared Rust target directory.
R9. Ontology licensing. Mitigation: default to MeSH, RxNorm and ICD only; avoid redistributing licensed content.
R10. Snapshot drift. Registry data changes constantly. Mitigation: pin snapshot dates per experiment and state them.
R11. Employer conflict or IP concerns. Mitigation: public data only, independent project, check the internship agreement and ask before showcasing it at work.
R12. Unsafe code bugs. Mitigation: isolation, fuzzing, differential tests, checksums.
R13. Benchmark unfairness claims. Mitigation: published methodology, raw data, Lucene tuning notes.

## 17. Cut list (in order)

1. PubMed second corpus.
2. Learned sequence tagger for eligibility.
3. Distilled cross-encoder.
4. Sharded scatter-gather mode.
5. Autocomplete and typo tolerance.
6. Elias-Fano comparison.
7. Incremental refresh job.
8. Phrase queries and positions (only if positions are not yet built).

Never cut: differential and property tests, the Lucene baseline, judged evaluation, the eligibility parser with its labeled evaluation, the explanations, safety and privacy requirements, Terraform and CI/CD, release gates, the storage cap check.

## 18. Checkpoints (no time bound)

The 26-checkpoint plan replaces the earlier week-based timeline. A checkpoint is a gate, not a duration: week N = checkpoint N, and a slip shifts the number, not the calendar. The full map with exit evidence and the pre-registered gate table is in docs/checkpoints.md.

Phase division:
- CP1-4 Foundations (M1 at CP4)
- CP5-8 Index engineering (M2 at CP8)
- CP9-13 Language and concepts (M3 at CP13)
- CP14-18 Eligibility engine (M4 at CP18)
- CP19-22 Learning and release engineering (M5 at CP22)
- CP23-26 Proof and polish (M6 at CP26)

Each checkpoint ends with a short written log. If a checkpoint slips, take the time from the next item in the cut list. External events (GATE, internship) change how fast checkpoints are completed, never their order.

## 19. Milestones and definition of done

M1 (CP4): end-to-end search on the full snapshot with a Lucene comparison on judged data.
M2 (CP8): compression and pruning tables, differential tests green.
M3 (CP13): staging deployment live over HTTPS, Terraform-managed.
M4 (CP18): eligibility parser and matcher with measured accuracy and explanations.
M5 (CP22): CI gates proven, rollback proven, privacy tests green, reranker serving.
M6 (CP26): v1.0 tagged, docs, benchmark pages, demo video.

Definition of done for v1.0
- A public link (live or static fallback) with search, filters, match mode and explanations, and the safety statement visible.
- README headline of measured numbers: trials indexed and snapshot date, index size and percent of raw text, p50 and p95 latency with hardware stated, nDCG@10 versus Lucene on named collections, eligibility parsing F1 and the matching tradeoff, monthly cost.
- A reproduction guide to rebuild the index and rerun benchmarks.
- A benchmark page with methodology, raw data and a "where we lose" section.
- A recorded CI run in which a harmful change is blocked.
- ADRs for the major decisions, a safety and limitations page, an ATTRIBUTION file.
- A disk report under the 16GB hard cap.

## 20. Metrics to track at each checkpoint

- Hours spent, with GATE and internship periods noted.
- Records ingested, parse failures, missing-field rates.
- Index size and percent of raw text, build time, peak RAM.
- p50, p95, p99 latency on the replay set.
- nDCG@10 on the CI fixture and the full collections.
- Eligibility parser F1 by type, labeled-trial count.
- Disk usage by category versus the 16GB cap (including WSL and Docker vdisks).
- AWS spend versus budget.
- Test counts, property test iterations, fuzzing hours.

## 21. ADR list

001 Language and component boundaries.
002 Bulk download versus API and snapshot pinning.
003 Tokenization and stemming for biomedical text.
004 Concept dictionary sources and licensing choices.
005 Query expansion design and weights.
006 Document store format.
007 Index layout (blocks, skip data, attribute columns).
008 Posting compression scheme.
009 Dynamic pruning algorithm.
010 Filter integration strategy.
011 Eligibility criterion model and rule representation.
012 Conservative matching and the unknown state.
013 Reranker features and Rust evaluation.
014 Explanation method.
015 Immutable versions and atomic swap.
016 Cloud topology and cost plan.
017 Release gate thresholds.
018 Privacy design for profiles.

## 22. Decisions (defaults applied)

D1. Language for the core: Rust.
D2. Eligibility parser implementation: Python at build time; port to Rust only if profiling shows it matters.
D3. PubMed corpus: off.
D4. Cloud design: Option A or B, decided at checkpoint 10 after measuring memory (default: Option A unless measured RSS is under 300MB, in which case Lambda stays viable).
D5. Custom domain: default to the CloudFront domain to avoid a recurring hosted-zone cost; revisit near launch.
D6. Sharding: off, since the corpus fits one node.
D7. Positions: on for title, summary and eligibility text; other fields added only by measurement.
D8. Ontologies: MeSH, RxNorm and ICD only (no UMLS).
D9. Labeled data size: 75 to 100 trials first; expand to 150 to 200 only if error bars demand it.
D10. Project name: browsPriv (working name; TrialScope was the placeholder). Check that the name and domain are free and do not imply affiliation with any organization.
D11. Storage cap: 16GB total, including WSL2 and Docker virtual disk files; CI check at 15GB.
D12. Quality gates: pre-registered in docs/checkpoints.md; lowering a gate requires a written note.

## 23. Appendix A: README headline template

TrialScope: a from-scratch search and eligibility-matching engine over N ClinicalTrials.gov studies (snapshot DATE).
- Quality: nDCG@10 of A on [collection] versus Lucene BM25 B; with expansion C; with reranker D.
- Speed: p50 E ms and p95 F ms on [exact hardware]; index G MB (H percent of raw text).
- Eligibility: criterion-type F1 of I and slot F1 of J on K hand-labeled trials; matching excludes a judged-eligible trial L percent of the time at the default setting.
- Release safety: relevance, eligibility, latency and size gates in CI; atomic index swap and rollback in under S seconds.
- Cost: runs on M dollars per month.
- Independent project on public data; not medical advice.

## 24. Appendix B: Facts to verify before committing

- Current size and format of the ClinicalTrials.gov bulk download and its terms of use.
- Which TREC Clinical Trials collections and judgments you can obtain, their licenses and the registry snapshot each uses.
- Licenses of BEIR datasets, scispaCy or any model you include, MeSH, RxNorm and any ICD source.
- What your AWS account's free tier or credit plan allows, which instance types are eligible, and exactly when it ends.
- Current free allowances for Lambda, S3, CloudFront, ECR and CloudWatch.
- The official GATE 2027 dates (they no longer affect the plan's structure, only its pace).
- Your internship agreement's terms on outside projects, intellectual property and publication.

## 25. Appendix C: Interview stories this project produces

- How you made retrieval correct and fast: differential testing of Block-Max WAND against an exhaustive reference, including filters.
- How you chose a compression scheme from measurements, and what happened to the numbers on a small corpus.
- How you evaluated honestly with judged data, topic-level cross-validation and a Lucene baseline.
- How you designed an eligibility parser to be conservative, and how you measured the cost of a false exclusion.
- How you handled a regulated-adjacent domain responsibly: wording rules, privacy by design, limits stated openly.
- How you stayed within a 16GB budget (including WSL and Docker virtual disks) and made a cost plan that survives credit expiry.
- How a CI gate caught a deliberately bad change.

## 26. Appendix D: first two checkpoints, concrete tasks

Checkpoint 1
1. Create the monorepo with toolchain pins, pre-commit hooks, Makefile, license.
2. CI skeleton with lint and test jobs.
3. AWS: MFA, budget alarm, zero-spend alert, OIDC role plan; open Billing, Free Tier and record rules and end dates in docs/budget.md.
4. Read your internship agreement's outside-activity and IP terms; note any question to ask HR.
5. Download the registry bulk snapshot; record the date and checksum; measure parse speed on a sample.
6. Write scripts/disk_report.sh and the storage check (Windows + WSL + virtual disks).
7. Compute average text size per field on a 10k sample.
8. Write ADR 001, docs/safety.md draft and the README skeleton.
9. Check name and domain availability for the project name.

Checkpoint 2
1. Confirm which judged collections you can obtain; document access steps and licenses.
2. Install Pyserini, index NFCorpus and SciFact, run BM25 baselines, record nDCG@10.
3. Download MeSH and RxNorm files; check licenses; note sizes.
4. Draft docs/formats.md with the trial schema.
5. Write the streaming parser for a sample of 1,000 studies and a schema validation test.
6. Written log with measured numbers and open questions.

## 27. Change control

- This PRD is versioned in the repository. Changes after checkpoint 4 need a short note in docs/decisions.md stating the change, reason and schedule impact.
- After checkpoint 22, new features are rejected unless they replace something of equal size.
- Checkpoint review: compare hours, milestones, storage and cost with this document; update the cut list when a risk materializes.
