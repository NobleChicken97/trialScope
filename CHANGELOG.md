# Changelog

All notable changes to TrialScope are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) for the
product version. The canonical version lives in `VERSION`; see `AGENTS.md`
(project-local rules) and `docs/research/VERSIONING.md` for the full policy.

## [Unreleased]

## [1.18.0] - 2027-01-02

### Added

- Reproducibility package (roadmap 8.2 / G5): `make reproduce`
  (`scripts/reproduce.sh`) rebuilds the demo parsed store, eligibility rules
  and search index from the pinned raw sample into `data/repro/`, verifies the
  raw SHA-256 and 9,000-line count fail-closed, uses relative paths, refuses a
  non-empty output directory, and writes a self-verified `SHA256SUMS` (11
  files, ~40 MB, ~200 s). `docs/REPRODUCIBILITY.md` records environment pins,
  input provenance, expected counts/hashes from two byte-identical runs and a
  fresh-clone walkthrough; `scripts/fetch_registry_sample.py` gains opt-in
  `--expected-sha256`/`--expected-count` fail-closed checks; `docs/reproduction.md`
  and the rebuild runbooks are corrected (eligibility v3, Node usage, pinned
  install) and the local-testing runbook's demo index figures are refreshed.

## [1.17.0] - 2027-01-02

### Added

- Evidence panel (roadmap 7.1 / F1): ingestion now keeps the registry
  `referencesModule` identifiers only (`references: [{pmid, type}]`; citation
  text and `seeAlsoLinks` are deliberately not stored; digits-only PMIDs,
  de-duplicated, capped at 50 per trial; schema/parser 1.2.0). The trial
  detail page gains a "Publications linked to this trial" section that links
  each PMID to PubMed and Europe PMC with the registry reference type
  (`RESULT`, `BACKGROUND`, `DERIVED`), validates PMIDs before building URLs,
  states that a linked publication is not a claim that it reports the trial's
  results, and offers PubMed / Europe PMC search links by NCT id when no
  publications are linked. `GET /api/v1/trial/{nct_id}` passes `references`
  through unchanged and `docs/api/openapi.yaml` documents the field. The demo
  store was rebuilt: 3,397 of 9,000 trials carry at least one reference
  identifier (15,736 identifiers kept).

## [1.16.0] - 2027-01-01

### Added

- Observability (E3-lite): Prometheus recording rules for request rate,
  latency quantiles, search availability and the 40 ms latency share,
  5xx ratio and cache hit ratio (`docker/prometheus/rules.yml`); a provisioned
  Grafana datasource and `trialscope-overview` dashboard with SLO, error
  budget, latency, verdict, rate-limit and memory panels
  (`docker/grafana/provisioning`, `docker/grafana/dashboards`); `docs/SLO.md`
  defines the availability (99.9%/7d) and search latency (p95 150 ms interim,
  40 ms stretch) SLOs and the error-budget policy. The compose stack now
  supplies `BROWS_PRIV_ADMIN_TOKEN` (local-dev default) to both the server and
  Prometheus so `/metrics` scraping works out of the box on loopback.

## [1.15.1] - 2027-01-01

### Added

- Mutation testing (roadmap 6.1 E1): a `mutation` CI job (schedule and manual
  dispatch only, four shards) runs `cargo-mutants` over
  `crates/eligibility/src/matcher.rs` with `.cargo/mutants.toml` scope and a
  20 s minimum test timeout, uploads each shard's `mutants.out` artifacts, and
  fails on missed mutants so test gaps surface in the nightly run;
  `docs/MUTATION.md` records scope, triage policy and the first-run checklist.
- Mutation triage (first run `53131349565`: 371 mutants, 256 caught, 93 missed,
  22 unviable, 0 timeout): 22 behavioural tests added for the eligibility
  matcher kill 85 of the 93 survivors; 8 proven-equivalent mutants are
  narrowly excluded in `.cargo/mutants.toml` with rationale. No production
  logic changed. The fuzz CI job is fixed to run `cargo-fuzz` from the repo
  root and the fuzz manifest carries the required `cargo-fuzz` metadata; the
  first dispatched run fuzzed both targets 5 minutes each with zero crashes.

## [1.15.0] - 2027-01-01

### Added

- FHIR R4 `ResearchStudy` export: `GET /api/v1/trial/{nct_id}/fhir` returns the
  trial record as a FHIR R4 `ResearchStudy` resource
  (`application/fhir+json`) with a documented registry-status to R4 status
  mapping (14 registry statuses covered; lossy mappings carry an explanatory
  note), identifiers, title, description, phase, category, condition,
  keywords, locations as CodeableConcept texts, period from valid partial
  dates, registry `relatedArtifact`, and the safety statement verbatim in a
  note. Fields the store does not hold (sponsor, contacts, protocol) are
  omitted rather than fabricated. The trial sheet gains an
  "FHIR R4 ResearchStudy export" link; OpenAPI documents the path and schema.

## [1.14.0] - 2027-01-01

### Added

- Geo/site search: trial site locations (facility, city, state, zip, country, lat/lon — contacts are never ingested) are kept through ingestion, and search gains proximity support. `GET /api/v1/search` accepts `lat`+`lon`, optional `radius_km` (pre-ranking filter over geo-complete sites) and `sort=distance`; JSON results carry `distance_km` to the nearest site when a point is given. Query grammar gains `city:` and `state:` filters. The web Advanced options gain Nearby inputs (latitude, longitude, within km) with an Apply button, a removable Nearby chip, a Distance sort that appears only when a point is set, and distance labels on result cards and the compact table; the compact URL state stores `geo=lat,lon[,km]` and round-trips through saved searches. Demo store and index rebuilt (9000 records, 34102 kept sites).
- Release workflow (`.github/workflows/release.yml`, `docs/RELEASING.md`):
  pushing a `v*` tag builds the server binary tarball with a sha256 file,
  generates CycloneDX SBOMs for Rust, Node and Python (validated
  fail-closed), creates GitHub build-provenance attestations for every asset
  and prepares a DRAFT GitHub Release with the CHANGELOG notes; manual
  `workflow_dispatch` runs are dry runs that attest and upload artifacts
  without publishing. Tags remain unsigned (annotated only), attribution
  rests on the GitHub attestations; verification with `gh attestation
  verify` is documented.

## [1.13.0] - 2027-01-01

### Added

- Local saved searches on the search page: a Saved searches (n) disclosure in
  the results toolbar saves the current search state (query, filters, sort and
  compare ids) in this browser only, restores it through the normal search
  path (input, filters, sort, compare bar and URL hash), and offers delete and
  clear-all. Capped at 20 entries with newest-first ordering and dedupe by
  state; stored under `trialscope-saved-searches` with a "saved on this device"
  notice — search state only, never a match profile. No accounts, no server
  storage, no alerts.

## [1.12.0] - 2026-12-31

### Added

- Search results can be compared side by side (up to three): compare
  checkboxes on the brief cards and compact table, a compare bar with
  removable chips, a transposed comparison table built from the result
  briefs (no score or winner column; parser counts labelled as such) and a
  print-only comparison that carries the same safety and authority text as
  the printable eligibility summary. Compare ids ride in the search fragment
  (`c=…`) without re-running the search when toggled.
- Typo tolerance on zero-result searches: a JSON search with no results now
  returns an additive `did_you_mean` (`corrected_query` plus per-token fixes)
  computed from the index vocabulary; results are never rewritten. Measured
  on the judged fixtures: nfcorpus nDCG@10 0.2435 typoed → 0.3019 corrected
  (clean 0.3532), scifact 0.8775 → 0.9152 (clean 0.9226), clean runs
  unchanged; see `docs/benchmarks/summary.md` ("Typo tolerance").

## [1.11.0] - 2026-12-30

### Added

- Match page accepts biomarker test results (free-text entries exactly as
  reported, e.g. `EGFR T790M`, `HER2-positive`): they reach the API as
  `biomarkers[]`, ride in the URL fragment (compact `b` key), and satisfy
  biomarker criteria by presence matching — blank means not tested, and a
  mismatch stays Unknown, never Violated. The matcher now treats wild-type
  and negative as one polarity class on both sides, so `HER2 negative`
  satisfies a HER2-negative criterion but no longer satisfies a
  HER2-positive one.
- Printable eligibility summary: a print-only rendering of the match
  response (full criterion text, verbatim safety wording, registry
  attribution) with Print buttons on the match results and trial sheet.
- Docker web image serves prerendered route shells directly (deep links no
  longer redirect to the container port); the compose stack was verified
  end-to-end.

## [1.10.0] - 2026-12-30

### Changed

- Rate limiting can key buckets on the CloudFront-set
  `CloudFront-Viewer-Address` header with `BROWS_PRIV_TRUSTED_PROXY` (viewer
  IP, peer fallback; `X-Forwarded-For` never trusted). Default peer keying is
  unchanged.
- Match page gains a "Use a sample profile" button (de-identified sample,
  fills and runs the match), an upfront hint that one of condition,
  medication or note is required, and narrow-viewport results scroll/focus
  after a successful match. The search hero gains clickable `Try:` example
  chips and a `Measured numbers` link to `/info`.

### Fixed

- Served eligibility rules default to `data/eligibility/v3` (parser 2.1.0,
  including biomarker criteria) in the server default, local stack, compose
  stack, loadtest/swap scripts and deploy scripts; the TREC-PM headline
  measurement was already computed with 2.1.0 output.

## [1.9.0] - 2026-12-29

### Changed

- Hydration now also adopts the prerendered shell for visits that carry search
  or match state in the fragment (`#q=`, `#p=`), a light palette, a saved
  compact result layout, a desktop-width filter rail or a legacy `#/match`
  hash. Those values are read through `useSyncExternalStore` hooks whose
  hydration snapshot reproduces the prerender environment, so React adopts the
  shell and switches to the browser's real state in the re-render right after;
  only unknown paths (and shells without markup) render fresh.
- `useTheme` follows OS palette changes until the visitor picks a theme.

### Fixed

- Match (`POST /api/v1/match`) now requires explicit `nct_ids` or at least one
  free-text field (`conditions`, `medications`, `notes`); a structured-only
  profile answers `400` with a clear message instead of evaluating every
  ruleset. Each candidate's stored record is read once instead of twice, and
  free text that parses to no positive term (`-placebo`) answers `400`, not
  `500`. The web match form validates the same rule with an inline message.
- Search (`GET /api/v1/search`) rejects a query with no positive free-text term
  or phrase (only `status:`/`phase:`/`country:` metadata filters or negations)
  with `400` instead of returning an empty `200`; `format=json` keeps the
  100-result cap while `csv`/`trec` lift it to 1000; `country:` matches a whole
  country name, not a substring.
- Eligibility: contraception, pregnancy-test, "prevent pregnancy" and "not
  pregnant" criteria are no longer marked violated for a non-pregnant profile;
  only positive pregnant-only wording requires pregnancy and ambiguous wording
  is unknown (662 of 856 non-pregnant inclusion `pregnancy` violations on the
  served v2 rules cleared).
- Release gate fails closed when a baseline collection, `ndcg@10`, `type_f1`
  or `slot_f1` is missing; registry refresh updates snapshot markers only after
  the rebuild and pointer move; full-registry ingest no longer finalizes a
  partial store after a blocked page (it keeps the incremental store for
  resume).
- Release-gate relevance scoring (`python -m eval.cli --metrics ndcg@10`)
  runs without numpy: the significance helpers are imported lazily, and the CI
  eval step runs with `pipefail` so a crashed scoring run cannot be hidden by
  the `tee` pipe.
- CI's server smoke step is guarded by the fixture detect flag like the other
  fixture steps. The web image has a `.dockerignore` for host build
  directories, copies only its build inputs so `npm ci`'s `node_modules` is
  kept, and pins its Node/nginx base tags.
- Known route paths are derived from `web/src/lib/staticRoutes.json` in the web
  app and the local stack; the local proxy caps forwarded request bodies
  (64 KiB, `413`); the remaining eligibility defaults (server default rules
  directory, loadtest/swap scripts) point at `data/eligibility/v2`.
- A `#` anchor (`#main`, `#term`) no longer wipes search or match state on
  `hashchange`, and a restored fragment whose state normalises differently
  (for example `rerank=1` turned off after a 400, or comma-split conditions)
  no longer freezes the URL sync.

## [1.8.0] - 2026-12-15

### Added

- `scripts/ui_audit.mjs`: a generic visual auditor. Routes × 320/390/768/1024/
  1280/1440 × dark/light × interaction states, checking horizontal overflow,
  text clipping, out-of-viewport elements, text and control overlap, touch
  targets under 24 px, focus visibility and sticky-header occlusion, SVG
  geometry, broken images, duplicate ids, dangling ARIA references, console and
  CSP errors, failed requests and axe. It writes screenshots and a JSON report
  to `qa-shots/`, groups failures by cause, and treats a 429 as an API skip
  rather than a product failure.

### Fixed

- Schematics: stage boxes are opaque and connectors are painted before them, so
  a zoomed stage no longer shows a neighbour's arrows through it and no rule
  crosses a label; all four columns share geometry; labels fit their boxes; the
  native `<title>` tooltips that covered headings are gone.
- Search result titles wrap instead of being clamped to two lines.
- The ranking detail panel stays in the document when collapsed, so its
  `aria-controls` target always resolves.
- Focused controls are no longer hidden under the sticky header
  (`scroll-padding-top`), and the filter row no longer clips a focused control.
- Prose, list, glossary, footer and reference-source links have a 24 px hit
  area; the latency percentile block reflows to a 2×2 grid on narrow screens.

### Changed

- Key terms keep the dotted accent underline at rest; every other term stays
  clickable and underlines on hover and keyboard focus.

## [1.7.0] - 2026-12-14

### Added

- Search results now explain their ranking. Each card shows the largest field
  contributions (`diabetes — eligibility text 18%, official title 18%, title
  16%`), flags concept expansions, and opens a table of every term/field
  contribution with TF, IDF, weight and contribution. The contributions were
  verified to sum exactly to the reported score (ratio 1.000000 on two live
  trials), which is what the footnote claims; when a reranker was used, a
  second block shows its score and features.
- `scripts/browser_qa.mjs` now covers the ranking panel and writes viewport
  screenshots to `qa-shots/` for human review.

### Changed

- Criteria no longer look underlined. The parsed spans lost their hairline
  border and the inline terms lost their permanent dotted underline; a term
  underlines only on hover or keyboard focus, and the hint says so.
- FIG. 03 hover zoom is `scale(1.35)` on both drawings, with 40-unit viewBox
  margins so a lifted edge stage cannot clip.
- The result-count row shows `<1 ms` instead of `0 ms` for sub-millisecond
  searches.

### Fixed

- Stale copy on the trial sheet said parsed spans were "underlined"; they are
  numbered only.

## [1.6.1] - 2026-12-14

### Changed

- The indexed-trial count and snapshot date now come from one file,
  `web/src/lib/siteFacts.json`, instead of the literal `9,000` repeated in
  thirteen places across the hero copy, the route metadata, the JSON-LD and the
  document head. `index.html` carries a `%INDEX_DOCUMENTS%` token that the build
  replaces, and the build fails if a token survives, so the copy and the
  metadata cannot drift apart when the index is rebuilt.
- CI actions are bumped to their current majors (`checkout@v7`,
  `setup-python@v7`, `setup-node@v7`), which also clears the Node 20
  deprecation warning GitHub was emitting for the old versions.

## [1.6.0] - 2026-12-14

The first-paint release.

### Added

- Static body prerendering: every route now ships real markup inside `#root`,
  so `/`, `/match`, `/about`, `/info`, `/glossary` and the 404 shell paint
  their header, safety banner and page content before a single byte of
  JavaScript runs. With scripts disabled each route has a heading and readable
  text instead of an empty root.
- The client hydrates that markup when it matches what the first render would
  produce, and renders fresh otherwise — a visit carrying search or match state
  in the fragment, a light-palette visitor, or an unknown path still gets a
  correct full render rather than a mismatched one.
- Route pages and the trial sheet load as split chunks behind an accessible
  loading state, with a boundary that reports a failed chunk fetch instead of
  leaving a blank pane.

### Changed

- Initial JavaScript fell from 94.5 KiB to 65.0 KiB gzip (−31%), and each route
  pulls only what it needs: `/match` 73.1, `/about` 70.9, `/info` 68.1,
  `/glossary` 71.2 KiB on the wire.
- Measured largest-contentful-paint medians improved from 500→364 ms (`/` at
  1280), 532→328 ms (`/` at 390), 440→272 ms (`/info` at 1280) and 368→264 ms
  (`/info` at 390). Cumulative layout shift stays 0.

### Fixed

- `scripts/seo_perf_audit.mjs` counted `<title>` across the whole document, so
  the inline SVG titles that give the diagrams their accessible names looked
  like duplicate page titles. It now counts inside `<head>` only.

## [1.5.1] - 2026-12-14

### Added

- A real not-found state: unknown paths get a prerendered 404 shell with
  `noindex` and a view that links back to Search, Match and About. The
  CloudFront function now maps each known route (`/`, `/search`, `/match`,
  `/about`, `/info`, `/glossary`) to its shell and everything else extensionless
  to the 404 shell instead of the home page.
- `/match` has its own prerendered shell. It previously served the home page's
  canonical and title while sitting in the sitemap.

### Fixed

- Contrast: input placeholders measured 4.12:1 in dark theme and now measure
  5.36:1; control boundaries measured as low as 1.26:1 and now measure
  3.58–4.05:1 in both themes. Disabled controls keep their inactive styling,
  which WCAG 1.4.3 exempts.
- Route changes move focus to the new page heading; previously focus stayed on
  the nav link that was pressed.
- A closed "Advanced options" disclosure no longer leaves its switches visible
  and tabbable.
- 320 px: no route overflows any more (previously 331 px dark / 323 px light at
  the narrowest width), and the duplicated header CTA is hidden below 375 px.
- The trial sheet shows a reader-facing sentence when the API fails instead of
  the raw `Failed to fetch`, matching the search and `/info` panels.
- Copy corrected against the API and the benchmark logs: "across 9,000" rather
  than "over 9,000"; the stat band says the 4.1 ms figure is the slowest
  query's p50; the latency panel says its counts are since process start; the
  About limitations text no longer claims matching was never evaluated on the
  TREC pairs the same page cites.
- The home page no longer renames its own tab when the app hydrates: shell and
  hydrated titles are the same string.

## [1.5.0] - 2026-12-14

### Added

- `/info` holds the query pipeline, the stat band and the live index, latency
  and demand panel, and joins the navigation as Search / Match / About / Info.
  `/` is now search-first: the search field sits at the top of the first
  viewport with results directly below.
- The reference layer grows from 21 to 65 cited terms, covers the raw registry
  criteria text (not only the parsed list), and adds a "key terms" chip row
  derived from the parsed criteria.
- A plain-language block on About states the problem, what TrialScope does and
  what it does not do.
- `scripts/browser_qa.mjs` audits every route at phone and desktop widths in
  both themes for overflow, duplicate ids, unnamed controls, console and CSP
  errors and axe violations, and exercises the match contradiction, the
  reference panel, the underline hierarchy and the FIG. 03 hover bounds.

### Changed

- Parsed criterion spans use a neutral hairline underline; the accent is
  reserved for interactive terms, so the page no longer underlines every
  criterion in magenta.
- FIG. 03 hover zoom is raised from `scale(1.035)` to `scale(1.15)` on the wide
  drawing and `scale(1.06)` on the narrow one.

### Fixed

- A profile that is both male and pregnant is rejected by the form and by the
  API with a clear message instead of returning trials.

### Security

- Removed the AWS account ID and the CLI principal name from every tracked
  markdown file, purged them from history across all branches and tags, and
  blocked Terraform state and provider caches in `.gitignore`.
- Added the `RequireMFAForSensitiveActions` policy: IAM, Organizations, Cost
  Explorer and Budgets mutations are denied unless the session is
  MFA-authenticated. Deploy paths (S3, CloudFront, SSM) are unaffected.

## [1.4.1] - 2026-12-13

### Fixed

- The CloudFront CSP (`script-src 'self'`) no longer blocks the pre-paint
  theme script. The palette initialiser is now the external `/theme.js`, so a
  light-theme visitor does not get a dark first paint.

## [1.4.0] - 2026-12-13

### Added

- Static prerendered HTML shells for `/about` and `/glossary`, with route
  titles, descriptions, canonicals and OG/Twitter tags visible before
  JavaScript runs. CloudFront maps only those two paths to their shells; other
  SPA routes and API status codes are unchanged.

## [1.3.0] - 2026-12-13

The measurement-surface release.

### Added

- The Search page's index-statistics panel now surfaces aggregate demand from
  `/api/v1/stats`: the query-length distribution, the long-query share, trial
  views, match requests and trial views per search. Counts are process-lifetime
  and aggregate-only; the panel says so.

### Fixed

- CloudFront no longer rewrites API 403/404 responses into the SPA shell with
  HTTP 200. A site-only viewer-request function handles extensionless routes;
  `/api/*` keeps its JSON status codes (a missing trial is now a real JSON 404).

## [1.2.0] - 2026-12-13

The data-presentation, trust and measurement release.

### Added

- Structured `brief` on every search result and match entry: status, phase,
  study type, dates, enrollment, countries, conditions, interventions, cleaned
  summary, criterion counts, age/sex and primary outcomes. Additive to
  `/api/v1/search` and `/api/v1/match`; no reindex.
- Trial brief result cards, a compact results table, a structured trial sheet
  (At a glance, What is being studied, Who can join, What is measured, Where
  and when, registry text) and match cards with facts and a trial-sheet action.
- Cited interactive reference layer: 21 NCI/MedlinePlus terms, inline criterion
  links, a related-term panel, FIG. 03 stage hover, and a `/glossary` page in
  the footer and sitemap.
- Privacy-safe demand measurement in `/api/v1/stats`: `query_shapes` (six
  fixed length buckets) and `events` (`trial_views`, `match_requests`). No query
  text, profile, IP, NCT id or per-user data is stored.
- Clean path URLs (`/`, `/search`, `/match`, `/about`, `/glossary`), per-route
  metadata, JSON-LD, sitemap/robots/manifest, an icon set and a 1200x630 OG
  card.

### Changed

- Page state stays in the URL fragment, so search text and match profiles never
  reach the static host or server logs.
- Mobile filter rail collapses to a strip with an active count; the mobile hero
  sizes to its content instead of a full viewport.
- Latency is published per class: short <=40 ms p95 (met), long <=150 ms p95
  interim (met), 40 ms stretch (unmet). The README separates the 615,411-study
  registry snapshot from the 615,622-document serving index.

### Fixed

- Eligibility verdict labels no longer clip at 1280px.
- Trial-sheet and card low-confidence counts share the API's 0.5 threshold.
- Compact results fit the 1280px results column; conditions sit under the title.

### Decided

- A 2026-12-13 six-juror court found full-registry latency as the next major
  investment guilty, 6-0. Product/growth/measurement is the next wave; the
  full-registry deploy stays a priced, evidence-triggered option.

## [1.1.0] - 2026-12-11

First release under the versioning policy in `AGENTS.md`. The earlier `v1.0`
tag is left untouched as history.

### Added

- Patient-to-trial ranking by disease and gene relevance, shown per result with
  an explanation (`relevance` in `POST /api/v1/match`); results are ordered by
  relevance inside each verdict group, with `rank_by=verdict` restoring the
  previous order.
- Trial detail now shows parsed eligibility criteria beside the registered
  text, with confidence indicators.
- `/api/v1/stats` latency summary (p50/p95/p99 and the request histogram).
- `GET /api/v1/suggest` autocomplete endpoint, and autocomplete in the web UI.
- Search options: sort, JSON/CSV/TREC export, per-request expansion toggle, and
  the learned reranker in the serving path.
- Shareable permalinks for search and match state.
- Incremental registry refresh with hot index swap and rollback.
- Full graphical redesign (TrialScope): design tokens, dark/light themes,
  editorial search/match/trial/about pages, responsive and print styles.
- Custom-domain support for CloudFront: ACM certificate in us-east-1,
  two-stage DNS validation, deployed at `trialscope.noblechicken.me`.

### Changed

- **Match explanations are objects, not strings.** Each entry is now
  `{line, text, kind}` instead of a rendered string. Clients that read
  `explanation` as `string[]` should read `explanation[].line`.
- One analyzer everywhere: the indexer now delegates to the engine tokenizer,
  and the evaluator matches the served duplicate-term policy. Served ranking is
  now proven equal to offline ranking.
- Segment builder defaults to 8,000,000 postings per segment (was 2,000,000):
  at full registry scale this cut cold p50 latency from 746 ms to 139 ms and
  the index from 1.5 GiB to 1.15 GiB.
- Eligibility parser 2.1.0: ontology-backed concepts, negation scope over list
  headings, multi-lab criteria, calibrated confidence, biomarker field.
- Storage cap raised from 16 GB to 40 GB (CI threshold 38 GB) after measuring
  ~951 GB free on the development filesystem.

### Fixed

- Nightly CI job now uses committed fixtures and an in-memory differential
  instead of looking for the gitignored `data/` directory, which made it skip
  on every run.
- Segment reader bounds a corrupted footer term count before allocating,
  preventing an attempted multi-gibibyte allocation on corrupt input.
- Parser false exclusions on negated compounds (`non-small cell lung cancer`),
  over-broad condition slots, age bounds read from non-age text, and generic
  negated slots; plus a safety gate that suppresses a likely-ineligible verdict
  unless a high-confidence, safe-kind criterion disqualifies.

### Security

- API origin restricted to the CloudFront origin-facing prefix list (no longer
  open to `0.0.0.0/0`); verified unreachable directly.
- CloudFront response headers policy: HSTS, `nosniff`, Referrer-Policy, and a
  Content-Security-Policy.
- `/metrics` requires the admin token and returns 404 when none is configured.
- Artifacts bucket versioning with a 30-day noncurrent-version lifecycle.
- CloudWatch alarms for instance status, CPU, and CloudFront 5xx errors.

[Unreleased]: https://github.com/NobleChicken97/trialScope/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/NobleChicken97/trialScope/compare/v1.0...v1.1.0
