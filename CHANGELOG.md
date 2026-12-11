# Changelog

All notable changes to TrialScope are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) for the
product version. The canonical version lives in `VERSION`; see `AGENTS.md`
(project-local rules) and `docs/research/VERSIONING.md` for the full policy.

## [Unreleased]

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
