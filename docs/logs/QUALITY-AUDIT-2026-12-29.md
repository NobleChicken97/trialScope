# TrialScope whole-repo quality audit - 2026-12-29

Read-only audit. No code was changed. No builds or servers were started (another
agent was running the test suite concurrently; the brief asked me not to).

Repo: WSL2 `/root/projects/trialscope`, `main` at `1aaa5ac` (1.8.0) plus an
uncommitted hydration change under `web/src/**` (in progress, owned by another
reviewer; not audited for style, no defect found in the parts I read).

**What this repo does:** TrialScope (internal name `browsPriv`) indexes
ClinicalTrials.gov trials with a from-scratch Rust search engine (BM25F +
Block-Max WAND) and serves a small HTTP API (search, suggest, trial detail,
profile extract, patient-to-trial match) behind a React/TypeScript static site.
Python tooling runs offline at build time: it ingests the registry JSON,
parses eligibility text into structured rules, and evaluates ranking quality.
**Load assumed:** a single local demo stack (`make local`, 9,000 trials) with
one to a few concurrent users, plus browser/API traffic that could come from
many users once it is hosted behind CloudFront again. There is no login and
every endpoint is public.

---

## Fix status (2026-12-29)

Fixed in the 2026-12-29 development cycle (see `docs/logs/SESSION-2026-12-29.md`):
#1 `PREGNANCY-CONTRA` (eligibility matcher), #2 `MATCH-FULLSCAN`, #3
`FILTER-ONLY-EMPTY`, #4 `EVAL-GATE-FAILOPEN`, #5 `REFRESH-MARKER`, #6
`INGEST-PARTIAL-FINAL`, #7 `DOCKER-NOIGNORE`, #9 `COUNTRY-SUBSTR`, #10
`OPENAPI-STALE`, #11 `FORMAT-KCAP`, #12 `ROUTE-LISTS` (web + local stack; the
CloudFront copy is cross-referenced), #13 `CI-SMOKE-UNGUARDED`, #14
`LOCAL-PROXY-BODY`, #15 `STALE-RULES-DEFAULT`, #18 `DOCKER-FLOATING`.

Still open from this audit: #8 `RATELIMIT-CDN` (rate limit keyed by peer IP is
per CDN edge when hosted behind CloudFront; hosting is paused), #16
`PARSER-V3-UNSERVED` (parser 2.1.0 output built but not served), #17
`CLAIMS-WEAK` (`claims_check.py` checks token presence, not attribution).

---

## Ranked findings

| # | Id | Title | Severity | Effort | One-line concrete case |
|---|---|---|---|---|---|
| 1 | `PREGNANCY-CONTRA` | Contraception / pregnancy-test criteria read as "must be pregnant" | Must fix | M | Profile `{age 30, female, not pregnant}` is shown a *violated* criterion on 109 trials, e.g. NCT01952340 "use an adequate method of contraception to prevent pregnancy" |
| 2 | `MATCH-FULLSCAN` | Structured-only match request evaluates every ruleset on every request | Must fix | M | `POST /api/v1/match {"age_years":45}` (the UI form allows age alone) scores all 8,984 trials, reading two records each, with no cache and a 5 s timeout |
| 3 | `FILTER-ONLY-EMPTY` | Search with only a field filter or only a negation returns empty | Must fix | S | `GET /api/v1/search?q=status:RECRUITING` returns `results: []` although the syntax docs list `status:` as a filter |
| 4 | `EVAL-GATE-FAILOPEN` | Release gate passes when a collection or metric key goes missing | Should fix | S | An empty metrics dir prints `SKIP relevance` and exits 0; an eligibility JSON without `type_f1`/`slot_f1` also passes |
| 5 | `REFRESH-MARKER` | Refresh advances snapshot markers before the index rebuild succeeds | Should fix | S | Index build fails after raw/manifest write; rerun sees `since=today`, fetches nothing, skips the rebuild with exit 0 and the server keeps the old index |
| 6 | `INGEST-PARTIAL-FINAL` | Streaming ingest finalizes a partial store after a failed page | Should fix | S | Page 300 of 616 fails: `docs.jsonl.zst` is rewritten as one frame and manifest says `records=500k`, no `complete` flag, only exit code 3 |
| 7 | `DOCKER-NOIGNORE` | No `.dockerignore`; `COPY web ./` overwrites the image's `npm ci` tree | Should fix | S | `docker compose up --build` sends ~10 GB context and copies host `web/node_modules` over the freshly installed one |
| 8 | `RATELIMIT-CDN` | Rate limit keyed by peer IP is per CloudFront edge behind the CDN | Should fix | S | 50 users on one edge each at 1 req/s exceed the 20 rps bucket; docs and openapi say "per client IP" |
| 9 | `COUNTRY-SUBSTR` | `country:` filter is a substring match | Should fix | S | `country:Guinea` returns Equatorial Guinea and Papua New Guinea trials; `country:India` matches British Indian Ocean Territory |
| 10 | `OPENAPI-STALE` | OpenAPI omits `rerank`/`expand`/`sort`/`format` and says expansion is not a parameter | Should fix | S | A client generated from the spec cannot send `format=csv`; spec text contradicts the web UI's own requests |
| 11 | `FORMAT-KCAP` | `format=json` lifts the documented k cap from 100 to 1000 | Should fix | S | `?q=cancer&format=json&k=1000` returns 1,000 full result objects; spec says values above 100 are capped at 100 |
| 12 | `ROUTE-LISTS` | The route table is copied in four places; `KNOWN_PATHS` is not derived | Should fix | S | Adding a route to `staticRoutes.json` leaves it missing from `KNOWN_PATHS`, `local_stack.mjs` and the CDN function: 404 shell and fresh render |
| 13 | `CI-SMOKE-UNGUARDED` | CI `gates` server-smoke step is unguarded by the fixture detect flag | Should fix | S | Checkout without `fixtures/judged`: earlier steps skip, smoke step waits 60 s for a server built against `target/gates/index` that was never built, then fails |
| 14 | `LOCAL-PROXY-BODY` | Local dev proxy buffers request bodies without a cap | Nice to have | S | A large POST to `127.0.0.1:3000/api/...` is accumulated in memory before forwarding |
| 15 | `STALE-RULES-DEFAULT` | Dev scripts still serve `data/eligibility/v1`; server default is v1 too | Nice to have | S | `scripts/loadtest.sh` and `swap_drill.sh` start the server on parser-1.0.0 rules while `make local` serves parser-2.0.0 rules |
| 16 | `PARSER-V3-UNSERVED` | Parser 2.1.0 output (v3) is never served; local stack serves parser 2.0.0 (v2) | Nice to have | S | The strict-age/biomarker fixes described in `parser.py` are in v3; `make local` and docs still point at v2 |
| 17 | `CLAIMS-WEAK` | `claims_check.py` only checks that a number token exists somewhere in the evidence docs | Nice to have | S | Any wrong claim whose digits happen to appear in another measurement passes; it does not match the number to its row |
| 18 | `DOCKER-FLOATING` | Web compose images use floating tags (`nginx:alpine`, `node:18-alpine`) | Nice to have | S | Server Dockerfile pins exact base tags; a future `nginx:alpine` pull rebuilds the image with a different base, unlike the pinned server image |

---

## What does each finding mean (plain English, with evidence)

### 1. `PREGNANCY-CONTRA` - Contraception / pregnancy-test criteria are read as "must be pregnant" (Must fix, M)

- **Where:** `crates/eligibility/src/matcher.rs:1188-1218` (`evaluate_pregnancy`),
  with the criterion classification in `python/eligibility_parser/classify.py:112-119`
  (`_PREGNANCY` matches "pregnan", "contracept", "child-bearing", ...).
- **What this is:** A criterion classified as `pregnancy` is evaluated only from
  its raw text: if any word starts with "pregnan" and the text contains no
  negation word (`not|non|no|negative|without`), the code decides the criterion
  means "the patient must be pregnant".
- **Problem:** Inclusion criteria that only ask for contraception, a pregnancy
  test, or "prevent pregnancy" contain the word "pregnancy" and no negation.
  They are evaluated as "must be pregnant" and a non-pregnant profile is marked
  **Violated**. I scanned the served rules file
  (`data/eligibility/v2/rules.jsonl.zst`, the one `make local` loads) with
  Python: 122 inclusion `pregnancy` criteria across 109 trials match this
  pattern. Example: NCT01952340, inclusion, kind `pregnancy`:
  `"Use an adequate method of contraception to prevent pregnancy (such as a double-barrier method or hormonal); 2."`
  Another: NCT01254617 `"FCBP must also agree to ongoing pregnancy testing"`.
  For a profile `{"age_years":30,"sex":"female","pregnant":false}` this
  criterion comes out as a violated inclusion: `violated_count` goes up, the
  explanation for the trial shows a violated criterion, and the verdict drops
  from `likely_eligible` to `possibly_eligible`.
- **Why it does not reach "likely ineligible":** all 122 of these criteria have
  parser confidence below 0.5, below `DEFAULT_EXCLUSION_CONFIDENCE = 0.8`
  (`matcher.rs:101`), so the safety gate downgrades the verdict. The wrong
  "violated" line and the downgrade still reach the user, and a trial with any
  other confident violation would be labelled likely ineligible partly on this.
- **Fix:** do not infer "must be pregnant" from the bare word "pregnancy".
  Require positive pregnant-only wording ("must be pregnant", "pregnant women
  only", "pregnancy required", ...) and treat contraception / pregnancy-test /
  "prevent pregnancy" / "avoid pregnancy" phrasing as "not pregnant" (or
  `Unknown`). Best place is the parser: add a `pregnancy_expected` slot (or
  map those phrasings to `negated`), and make `evaluate_pregnancy` read the
  slot, falling back to `Unknown` when the text is ambiguous. Add tests for the
  three phrasings above.
- **If we skip it:** on 109 trials a non-pregnant woman sees a criterion marked
  "violated" that actually says "use contraception", and eligible trials are
  reported as only possibly eligible. This is a patient-facing correctness bug
  in the safety-critical part of the product.

### 2. `MATCH-FULLSCAN` - A profile without free text scans the whole corpus on every match request (Must fix, M)

- **Where:** `crates/server/src/matching.rs:467-496` (`candidates`), `501-574`
  (`ranked`), `623-653` (`run_match_with_config`), and the double record read
  at `matching.rs:316` (`relevance_of`) and `537-542` (`ResultBrief`).
- **What this is:** The candidate set is the search result when
  conditions/medications/notes give some query text, but when there is no text
  at all the code takes every key of `state.rules`. Each candidate then reads
  its stored JSON record twice (once for relevance, once for the brief) and
  runs the rule evaluation and relevance scoring.
- **Problem:** The web form allows a profile with only age, sex, pregnancy,
  performance status or one lab value; `MatchPage.validate`
  (`web/src/components/MatchPage.tsx:177-182`) accepts that because the body
  has at least one field. The request body has no `conditions`/`medications`/
  `notes`, so `query_text()` is empty and one request evaluates all 8,984
  rulesets in the local store (615k in the full-registry setup), uncached,
  doing about 18k record reads and JSON parses. `REQUEST_TIMEOUT` is 5 s
  (`routes.rs:55`), so this either burns seconds of CPU per request or returns
  504. The rate limiter allows 20 rps.
- **Fix:** in `run_match_with_config`, require either `nct_ids` or a non-empty
  query text; answer 400 like the search page's "enter a search term" (the UI
  can say the same); or shortcut to a bounded candidate list. Also read the
  record once and reuse it for brief and relevance.
- **If we skip it:** `POST /api/v1/match {"age_years":45}` on the full index
  runs for minutes against a 5 s timeout; on the local 9k index it is a
  multi-second CPU spike per click and repeated clicks stall the single
  process.

### 3. `FILTER-ONLY-EMPTY` - A query made only of field filters or negations returns nothing (Must fix, S)

- **Where:** `crates/server/src/search.rs:1230-1286` (`expand_clauses` sends
  `status:`/`phase:`/`country:` to `filters` only), engine
  `crates/engine/src/bm25f_retriever.rs:357-360` and its test
  `zero_k_and_empty_plans_return_nothing` at `:1109-1119` (empty plan returns
  no hits).
- **What this is:** `status:`, `phase:` and `country:` clauses become metadata
  filters over the retrieved candidates; the retrieval plan only contains
  free-text terms and phrases. With no positive text term the plan is empty and
  retrieval returns nothing before the filters are applied.
- **Problem:** `GET /api/v1/search?q=status:RECRUITING` returns
  `{"results":[]}` with HTTP 200. Same for `?q=country:India`,
  `?q=phase:PHASE3`, and a negation-only query like `?q=-placebo`. The query
  syntax is advertised in `docs/api/openapi.yaml:155-160` and in the web
  parser docs (`web/src/lib/filters.ts:6-10`), so an API client gets a silent
  wrong answer ("no trials match") rather than an error. The web UI has a
  workaround comment for exactly this
  (`web/src/components/SearchPage.tsx:135-137`: "filters wait for a text
  query"), which shows it is known behaviour rather than a contract.
- **Fix:** smallest fix: reject with 400 "add a free-text term; filters need
  one" when the parsed query has no positive term/phrase (the UI already does
  this on the client). Better: evaluate filter-only queries against the
  attribute columns or a match-all plan. Either way add a test.
- **If we skip it:** filtering by status from the API or a saved query link
  silently says there are zero matching trials.

### 4. `EVAL-GATE-FAILOPEN` - The release gate passes when measurements disappear (Should fix, S)

- **Where:** `scripts/eval_gate.py:109-130` (`check_relevance`) and `:151-165`
  (`check_eligibility`).
- **What this is:** The gate is fail-closed for a missing metrics file in CI
  (`${VAR:?}`), but inside the file it only checks collections/metrics that
  are present.
- **Problem:** A metrics directory that is empty or lacks `ndcg@10` for both
  collections prints `SKIP relevance: no collection produced ndcg@10` and
  returns no failures; `GATE PASSED` with exit 0. A renamed collection (e.g.
  `nfcorpus` -> `nfcorpus2`) is skipped silently (`if actual is None: continue`).
  Likewise an `eligibility.json` object without `type_f1`/`slot_f1` prints two
  SKIP lines and passes. In CI the previous steps use `set -eu`, but an eval
  bug that writes an empty run (for example `beir_eval` producing zero
  queries) would pass the relevance gate.
- **Fix:** when CI supplies metrics (or always when `--metrics` is given),
  fail if any baseline collection is missing the metric, and fail if the
  eligibility JSON lacks `type_f1` or `slot_f1`.
- **If we skip it:** the pre-registered gate can go green while measuring
  nothing.

### 5. `REFRESH-MARKER` - Refresh writes the new snapshot marker before the rebuild succeeds (Should fix, S)

- **Where:** `scripts/refresh_registry.py:487-504` (`main`), `:327-349`
  (`update_manifest`), `:257-277` (`_markers` / `default_since`).
- **What this is:** `main` writes the merged raw store and updates the manifest
  (including `snapshot_date = today` and `last_update_post_date`) and only then
  runs `run_rebuild` (ingest -> parser -> `cargo run ... build_index`) and moves
  the pointer.
- **Problem:** If any rebuild step fails (cargo error, disk full), the manifest
  already says the snapshot is today. The next default run computes
  `--since = max(snapshot_date, last_update_post_date, last_refresh) = today`,
  fetches nothing (`fetched == []`), hits `if not fetched: ... skipping the
  rebuild; return 0`, and the pointer still serves the old index. The updates
  fetched in the failed run are in the raw file but never rebuilt or served,
  and every rerun repeats "no updated studies fetched" with exit 0.
- **Fix:** update the manifest's snapshot/update markers only after the pointer
  moves (write the raw store first, keep old markers until swap), or skip only
  when the pointer's index is at least as new as the manifest.
- **If we skip it:** one failed rebuild leaves refresh permanently stuck in a
  "nothing new" loop while the served index falls behind.

### 6. `INGEST-PARTIAL-FINAL` - Streaming ingest finalizes a store after a page failed (Should fix, S)

- **Where:** `scripts/ingest_registry_full.py:504-593` (`finalize_store` is
  called even when `blocked is not None`), `:584-593` (progress says
  `finalized: True`), `:611-613` (returns 3).
- **What this is:** When a page token fails after retries the loop breaks with
  `blocked` set and the code still runs `finalize_store`, rewriting
  `docs.jsonl.zst` into one frame, writing `nct_index.json.zst`, `stats.json`
  and `manifest.json` as a normal complete store, and marks the checkpoint
  finalized.
- **Problem:** The manifest has no "partial/incomplete" flag and its counts
  look like a valid snapshot (e.g. 500,000 records). Only the exit code 3 and
  the stderr line say it is incomplete. Any caller that ignores the exit code
  (or reads the manifest) treats a truncated registry as the whole thing; a
  later snapshot diff would see hundreds of thousands of studies as "removed".
- **Fix:** do not finalize when `blocked` is set (leave the incremental file
  and checkpoint for resume), or write `"complete": false` + `blocked` into the
  manifest and refuse to write a final store unless `--allow-partial` is given.
- **If we skip it:** a single failed page can produce a normal-looking store
  missing most of the registry.

### 7. `DOCKER-NOIGNORE` - No `.dockerignore`; the web image copies the host `node_modules` (Should fix, S)

- **Where:** repo root has no `.dockerignore`; `docker/web.Dockerfile:15-23`
  (`COPY web ./` after `RUN npm ci`), `docker/compose.yaml:16,38`
  (`context: ..`), `docker/server.Dockerfile:5` (build context is the repo
  root).
- **What this is:** Docker sends the whole build context to the daemon and
  `COPY web ./` overwrites everything in `/app`, including the `node_modules`
  that `npm ci` just installed.
- **Problem:** This checkout is ~9.6 GB with `data/`, `target/`, `.venv/`,
  `web/node_modules/`, `.git/`; none is excluded, so every `docker compose
  up --build` uploads that to the daemon and bakes/layers host-specific files.
  `COPY web ./` then replaces the lockfile-exact install with the host's
  `node_modules` (and any stale `web/dist`), defeating the reproducible build
  the comment on line 20 claims.
- **Fix:** add a root `.dockerignore` excluding `data`, `target`, `.venv`,
  `.git`, `node_modules`, `web/dist`, `qa-shots`, `*.zst`, caches. Optionally
  copy only `src`, `public`, config files and `scripts` in the web image.
- **If we skip it:** docker builds are slow, large and non-reproducible, and
  can pick up host modules the lockfile does not name.

### 8. `RATELIMIT-CDN` - The per-IP rate limit is per CDN edge behind CloudFront (Should fix, S)

- **Where:** `crates/server/src/rate_limit.rs:9-11` ("direct peer address,
  never a forwarded header"), `crates/server/src/routes.rs:945-953`
  (`peer_ip`), `docs/api/openapi.yaml:144-146` ("20 req/s per client IP"),
  `infra/modules/cdn/main.tf:167-176` (`/api/*` forwarded to the server).
- **What this is:** The bucket key is `ConnectInfo<SocketAddr>.ip()`. Behind
  CloudFront the peer is a CloudFront edge address, not the user.
- **Problem:** All users served by the same CloudFront edge share one 20 rps /
  burst 40 bucket, so 50 users each searching once per second get 429s, and a
  single client can exhaust the bucket for everyone on that edge. The docs
  promise a per-client limit. (Hosting is paused; this is the behaviour when a
  CDN-fronted deployment returns.)
- **Fix:** when a trusted-proxy flag is enabled, key the limiter on the
  CloudFront-set viewer address header (not a client-controlled
  `X-Forwarded-For`), or lower/remove the doc claim and document the edge-wide
  bucket.
- **If we skip it:** the rate limit does not protect per user and causes
  collateral 429s for unrelated users behind the same edge.

### 9. `COUNTRY-SUBSTR` - `country:` is a substring match (Should fix, S)

- **Where:** `crates/server/src/search.rs:1596-1613` (`country_matches` uses
  `country.to_ascii_lowercase().contains(&wanted.to_ascii_lowercase())`).
- **What this is:** A `country:` filter matches any stored country string that
  contains the typed value.
- **Problem:** `q=diabetes country:Guinea` also matches trials in Equatorial
  Guinea and Papua New Guinea; `country:India` matches "British Indian Ocean
  Territory"; `country:Niger` matches Nigeria. The stored list holds full
  country names from the registry, and the web UI sends exact names from its
  option list, so exact case-insensitive equality is the intended semantics.
  (`phase:` is also substring, which is deliberate for `PHASE2,PHASE3`.)
- **Fix:** compare with `eq_ignore_ascii_case` against each country in the
  record. Add a test with `country:Guinea` against a "Papua New Guinea" record.
- **If we skip it:** the country filter silently returns trials in countries
  the user did not pick.

### 10. `OPENAPI-STALE` - The API spec omits four live search parameters and denies one of them (Should fix, S)

- **Where:** `docs/api/openapi.yaml:125-165` (parameters list has only
  `RequestIdHeader`, `SearchQuery`, `SearchK`, `AgeYears`, `Sex`; lines
  137-142 state "Concept expansion is a process-wide server setting, not a
  query parameter") and `:524-600` (parameter components), against
  `crates/server/src/routes.rs:61-83` (`rerank`, `expand`, `sort`, `format`).
- **What this is:** The served API accepts `rerank=on|off`, `expand=on|off`,
  `sort=relevance|start_date|enrollment`, `format=json|csv|trec` (`SearchParams`
  in `routes.rs`); the web client sends `rerank`, `expand`, `sort`, `format`
  (`web/src/api.ts:511-533`). The spec documents none of them and explicitly
  says expansion is not a parameter.
- **Problem:** The route-coverage test (`crates/server/tests/openapi_routes.rs`)
  compares only paths and methods, so the drift is not caught. Any client
  generated from the spec cannot request a CSV/TREC export or a sort order, and
  a reader is told the opposite of what the server does.
- **Fix:** add the four parameters (and `format`'s effect on `k`, see #11) to
  `openapi.yaml`, remove the stale sentence, and extend the spec test to
  compare parameter names.
- **If we skip it:** the published contract stays wrong for a feature the UI
  already uses.

### 11. `FORMAT-KCAP` - `format=json` lifts the k cap to 1000 (Should fix, S)

- **Where:** `crates/server/src/routes.rs:553-558`:
  `let max_k = if params.format.is_some() { MAX_EXPORT_K } else { MAX_K };`
- **What this is:** The export cap (`MAX_EXPORT_K = 1000`) applies whenever any
  `format` is present, including `format=json`, which is the normal JSON
  response.
- **Problem:** `GET /api/v1/search?q=cancer&format=json&k=1000` returns 1,000
  full result objects (snippet, brief, per-term explanation). The spec
  (`openapi.yaml` `SearchK`) says "values above 100 are capped at 100", and the
  parameter itself is undocumented. That is a ~100x response size and scoring
  work for a request the limit was meant to bound, and `format=json` is
  indistinguishable from no format to a caller.
- **Fix:** lift the cap only for `Csv` and `Trec`
  (`matches!(params.format, Some(FormatParam::Csv | FormatParam::Trec))`).
- **If we skip it:** one unauthenticated request can pull 1,000 full results
  and bypass the documented k cap.

### 12. `ROUTE-LISTS` - Route list lives in four places and one copy is hardcoded (Should fix, S; lean)

- **Where:** `web/src/lib/meta.ts:23-30` (`KNOWN_PATHS` hardcoded),
  `web/src/lib/staticRoutes.json` (source for `prerender.mjs`),
  `scripts/local_stack.mjs:306-313` (`SHELLS`), and
  `infra/modules/cdn/main.tf:104-114` (CloudFront JS `shells`).
- **What this is:** The set of served routes and their shell files is repeated
  in the prerender metadata, the client `KNOWN_PATHS`, the local dev proxy and
  the CDN function. Only `prerender.mjs` reads `staticRoutes.json`.
- **Problem:** Adding a page to `staticRoutes.json` gives it a prerendered
  shell, but `isKnownPath` returns false, so `shouldHydrate` (`hydration.ts`)
  forces `createRoot`, the local proxy serves the 404 shell for it, and
  CloudFront does the same. Nothing fails at build time.
- **Fix:** derive `KNOWN_PATHS` from `staticRoutes.json` (plus `/` and
  `/search`), and have `local_stack.mjs` read the same JSON; for the CDN
  function either generate the `shells` map at apply time from the same file
  or keep one shared JSON in the repo and document the fourth copy.
- **If we skip it:** the next route addition works in dev on direct paths and
  breaks on the supported local stack and any CDN deployment.

### 13. `CI-SMOKE-UNGUARDED` - The CI server-smoke step does not check the fixture guard (Should fix, S)

- **Where:** `.github/workflows/ci.yml:414-425` (detect guard), `:494-515`
  (guarded steps that build `target/gates/index` and `fixtures/store` based
  paths), `:543-578` ("Server smoke test", no `if:` guard).
- **What this is:** Every fixture-dependent step in the `gates` job carries
  `if: steps.detect.outputs.exists == 'yes'`; the server smoke test does not.
- **Problem:** On a checkout without `fixtures/judged/nfcorpus/corpus.jsonl`
  (the workflow's stated "skip cleanly on a fresh checkout" rule, lines 3-5),
  the fixture index is never built, then the smoke step runs
  `./target/release/browspriv-server --index target/gates/index`, loops 60
  times waiting for `/healthz`, and fails the job.
- **Fix:** add the same `if:` guard to the smoke step (and to "Property-test
  slice" for consistency, though that one has its own Cargo check).
- **If we skip it:** the fresh-checkout promise is false and a CI run without
  fixture data fails for an unrelated reason.

### 14. `LOCAL-PROXY-BODY` - The local dev proxy buffers request bodies without a limit (Nice to have, S)

- **Where:** `scripts/local_stack.mjs:332-335` (`proxyApi` collects chunks
  into an array before forwarding).
- **What this is:** Every `/api/*` POST through the port-3000 proxy is read
  fully into memory, then re-sent to the API server, which applies its own
  8 KiB limit only after the proxy has already buffered everything.
- **Problem:** A POST of a few hundred MB to `127.0.0.1:3000/api/v1/match`
  makes the local Node process hold it in memory and duplicates it (Node copy
  + API copy). Local-only, so low risk.
- **Fix:** stop reading and return 413 once the accumulated length exceeds the
  API's limit (8 KiB for match/extract), or stream the request to the upstream.
- **If we skip it:** a local test tool or runaway client can OOM the dev proxy.

### 15. `STALE-RULES-DEFAULT` - Dev scripts and the server default still point at `data/eligibility/v1` (Nice to have, S)

- **Where:** `scripts/loadtest.sh:58,128,351`,
  `scripts/swap_drill.sh:41,136`, `crates/server/src/state.rs:58`
  (`DEFAULT_RULES_DIR = "data/eligibility/v1"`).
- **What this is:** `make local`, `docker/compose.yaml`, the local-stack
  defaults and the docs all serve `data/eligibility/v2` (parser 2.0.0), but
  the load-test and swap-drill scripts start the binary on `v1` (parser 1.0.0)
  and the binary's own default is `v1`. The runbook notes the default in
  `docs/runbooks/local-testing.md:81` ("Always set this").
- **Problem:** `scripts/loadtest.sh` and `scripts/swap_drill.sh` measure and
  exercise the server against old rules, so their numbers and reload tests do
  not describe the supported stack; running the binary without flags silently
  serves v1 rules while the docs say v2 is the data the demo ships.
- **Fix:** change the two scripts (and the Rust default) to `v2`; keep the
  runbook note only if the default must stay.
- **If we skip it:** benchmark and drill results come from different rules than
  the product uses.

### 16. `PARSER-V3-UNSERVED` - Latest parser output (v3) is built but never served (Nice to have, S)

- **Where:** `python/eligibility_parser/parser.py:42` (`PARSER_VERSION =
  "2.1.0"`), `data/eligibility/v3/manifest.json` (`parser_version: 2.1.0`,
  built 2026-12-09), while `scripts/local_stack.mjs:59`, `README.md:45`,
  `docker/compose.yaml:24`, `docs/runbooks/local-testing.md:47` and
  `scripts/deploy_instance_setup.sh:34` all point at `v2`
  (`parser_version: 2.0.0`).
- **What this is:** The parser code now emits 2.1.0 (strict age constructions,
  biomarker slots, generic condition handling, per the version comment), and a
  v3 artifact exists on disk, but every supported entry point serves v2.
- **Problem:** `make local` and the compose stack evaluate matches with the
  older parser output, so parser fixes in 2.1.0 are not visible in the demo.
- **Fix:** point the local stack, compose, runbook and README at `v3` (or the
  newest verified artifact), or add a note saying v3 is provisional and why it
  is not served.
- **If we skip it:** the demo and the parser code disagree.

### 17. `CLAIMS-WEAK` - `claims_check.py` checks token presence, not attribution (Nice to have, S)

- **Where:** `scripts/claims_check.py:41-46, 63-72`.
- **What this is:** The check collects every numeric token from the README
  headline table and verifies the same token string appears somewhere in any
  Markdown file under `docs/logs` or `docs/benchmarks`.
- **Problem:** There is no link between the claim's row and the evidence row.
  Changing "nDCG@10 on TREC Clinical Trials 2021" from 0.4349 to 0.3644 (a
  number that appears in the same row as Lucene's score) still passes, because
  the token exists in the corpus. The gate catches new numbers, not swapped or
  misattributed ones.
- **Fix:** match each claim token within the same row's evidence line, or
  require an explicit `docs/benchmarks/summary.md` anchor per headline row.
- **If we skip it:** the "every number is traceable" guard is weaker than it
  looks; a number copied into the wrong cell is not caught.

### 18. `DOCKER-FLOATING` - Web compose images use floating tags (Nice to have, S)

- **Where:** `docker/web.Dockerfile:15` (`node:18-alpine`) and `:143`
  (`nginx:alpine`), compared with `docker/server.Dockerfile:5-7`
  ("Base tags are pinned to exact minor versions", `rust:1.100-slim-bookworm`,
  `debian:bookworm-slim`).
- **What this is:** Two base images resolve to whatever `alpine` points at on
  the build day; the rest of the compose stack (`prom/prometheus:v2.55.0`,
  `grafana/grafana:11.2.0`) and the server image pin their bases.
- **Problem:** Rebuilding the web image later can silently change Node or
  nginx versions (and the README states Node 20+ as the prerequisite while the
  image uses 18), so the build is not reproducible and cannot drift only
  through the lockfile.
- **Fix:** pin exact tags (`node:20-alpine` or a minor, `nginx:1.27-alpine`),
  optionally with digests as the server Dockerfile comment plans.
- **If we skip it:** a future `docker compose up --build` can fail or change
  behaviour without any repo change.

---

## What I read

- Root: `README.md`, `AGENTS.md`, `Makefile`, `Cargo.toml`, `VERSION`,
  `web/package.json`, `python/pyproject.toml`, `.gitignore`, `docker/compose.yaml`,
  both Dockerfiles, `docs/api/openapi.yaml` (search + parameters + error
  responses), `docs/runbooks/local-testing.md` (grep), `staticRoutes.json`.
- Rust (`crates/server/src`): `lib.rs`, `main.rs`, `routes.rs` (params, handlers,
  middleware, auth, limits), `search.rs` (planning, expansion, filters,
  snippets, sorting), `state.rs` (load, cache, store), `matching.rs`,
  `profile.rs`, `brief.rs`, `rules.rs`, `records.rs`, `snippet.rs`,
  `suggest.rs`, `export.rs`, `rate_limit.rs`, `swap.rs`, `logging.rs`,
  `metrics.rs` (first half + histogram). Engine: `query.rs`, `tokenizer.rs`,
  `planning.rs`, `bm25f_retriever.rs` (retrieve entry + empty-plan test).
  Eligibility: `matcher.rs`, `relevance.rs` (core scoring + demographic), tests
  lists. Indexer: `attributes.rs` constants and code table only.
- Python: `ingest/parse.py`, `ingest/store.py`,
  `eligibility_parser/{parser,classify,segment,slots(cli part),cli}.py`,
  `eval/significance.py`. I also ran two small read-only Python scripts with
  `.venv` Python + zstandard over the served v2 rules file to count the
  pregnancy misfires and inspect `sex`/`age`/`lab` criteria distributions.
- Scripts: `local_stack.mjs`, `public_smoke.py`, `version.sh`, `eval_gate.py`,
  `ci_secret_scan.sh`, `claims_check.py`, `refresh_registry.py` (merge, fetch,
  manifest, rebuild), `ingest_registry_full.py` (main loop + finalize).
  `.github/workflows/ci.yml`: top, `rust`, `gates`, `nightly`, `ci-status`.
- Web: `SearchPage.tsx` (state/request/URL sync), `MatchPage.tsx` (request
  building, validation), `api.ts` (tail), `urlstate.ts`, `filters.ts`
  (composeQuery), `lib/meta.ts` (known paths), `scripts/prerender.mjs`,
  `lib/hydration.ts` + the uncommitted hydration/router/theme/fragmentState/
  mediaQuery/resultView/ThemeToggle/entry-server diff for defects only (none
  found in what I read).
- Infra: `infra/modules/cdn/main.tf`.
- Data inspected read-only: `data/eligibility/{v1,v2,v3}/manifest.json`,
  `data/indexes/v2/index.manifest.txt`, `data/` directory layout.

## What I did not read

- `crates/engine/src/{postings,segment_index,segment_reader,source,pruning,
  rerank,concepts,bm25,bm25f,scoring,analysis}.rs` bodies (only signatures and
  call sites reached from server), `crates/engine/tests/*`,
  `crates/indexer/src/{codec,builder,segment,fields,attributes}.rs` bodies.
- `crates/tools/**`, `crates/server/src/bin/**`, `crates/server/tests/**`
  bodies (only grep hits), `crates/eligibility/src/{criterion,explanation}.rs`
  bodies, `crates/eligibility/tests/*`, `crates/server/src/fixtures.rs`.
- `python/ranker/**`, `python/labeling/**`, `python/nlp/**`,
  `python/eval/{cli,io,metrics}.py`, `python/ingest/{cli,schema}.py`,
  `eligibility_parser/{concepts,calibration}.py` and most of `slots.py`
  (regexes, NegEx triggers), `python/tests/**`.
- Most of `scripts/**`: `browser_qa.mjs`, `ui_audit.mjs`, `seo_perf_audit.mjs`,
  `eval_trec_pm.py`, `refresh_and_swap.sh`, `loadtest.sh` body,
  `swap_drill.sh` body, `make_fixture.sh`, `make_store_fixture.sh`,
  `fetch_*.sh/py`, `disk_*.sh`, `deploy_*`, `ingest_registry_full.py` early
  fetch/degrade helpers (lines 1-410).
- `infra/envs/**`, all Terraform modules except `cdn/main.tf`, `docker/prometheus.yml`.
- `web/src/components/*.tsx` other than SearchPage/MatchPage (TrialDetail,
  ResultCard, AboutPage, GlossaryPage, ...), `web/src/styles/**`, all
  `*.test.ts(x)`, `web/vite.config.ts`, `web/index.html`, `web/scripts` other
  than prerender.
- `docs/**` other than the files named above (checkpoints, ROADMAP, PRD, logs,
  benchmarks, ADRs were not re-audited).
- Did not run `cargo test`, `npm test`, `pytest`, `make local`, or CI; no
  build or server start. The reproduction for finding 1 is a code-path reading
  plus the rules-file scan; findings 2/3/9 are code-path readings, not live
  HTTP requests.

---

**Verdict:** Fix the three correctness bugs first (pregnancy criteria scoring
contraception as "must be pregnant", structured-only match scanning the whole
corpus, filter-only search returning silent empty), then close the fail-open
release gate and the refresh/ingest partial-store paths.

**Lean:** ~-25 lines possible by deriving the duplicated route list from one
source (#12); -0 dependencies possible.

**Not checked:** the things listed under "What I did not read", and no test or
build output was produced because the brief reserved the test suite for another
agent.
