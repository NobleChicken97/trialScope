# CP18 web log - browsPriv frontend v1 (search)

Started: 2026-12-06.

Scope: the web product layer of PRD section 7.8, search page only, built
against the public API v1 implemented in `crates/server`. Match mode, the
About page and the richer filter-backed search are follow-ups; the filters are
rendered disabled because the API accepts only `q` and `k` today.

Toolchain: Node v18.19.1 and npm 9.2.0 (WSL2 Ubuntu). Vite 5 is used because
Vite 6/7 drop Node 18 support. Every direct dependency is pinned exactly in
`web/package.json`, and `web/package-lock.json` locks the whole tree.

## What was built

`web/` (Vite `react-ts` scaffold, then replaced):

- `src/api.ts` - typed client for `GET /api/v1/search?q=&k=`,
  `GET /api/v1/trial/{nct_id}` and `GET /api/v1/stats`. Types mirror the Rust
  structs in `crates/server/src/routes.rs` and `search.rs`
  (`SearchResult`, `Explanation`, `TermExplanation`, `SearchResponse`,
  `StatsResponse`) plus a permissive `TrialRecord` for the stored normalized
  record. Base URL from `VITE_API_BASE`, default `http://localhost:8080`.
  Non-2xx responses become `ApiError` with the server's `error` message;
  aborted requests are recognized by `isAbortError`.
- `src/components/SearchBar.tsx` - labeled search input, 400 ms debounced
  live search, Enter (form submit) searches immediately, stale debounce
  timers are suppressed after submission, submit button disabled while
  empty or busy.
- `src/components/Filters.tsx` - status, phase, country, age and sex
  selects, disabled with a "Coming soon" title and a visible explanation.
  No query parameter is invented: the API has none for these yet.
- `src/components/ResultCard.tsx` - title, NCT id, status badge, phase,
  conditions, highlighted snippet, score, "Why this result" toggle with a
  per-term table (term, IDF, contribution) and `aria-expanded`/`aria-controls`.
- `src/components/StatusBadge.tsx` - status label plus a shape glyph
  (`●` recruiting, `✓` completed, `■` terminated, `?` unknown, ...), so the
  status never depends on color alone.
- `src/components/TrialDetail.tsx` - modal dialog (`role="dialog"`,
  `aria-modal`, `aria-busy`), fetches the trial on open, renders facts
  (conditions, countries, age range, sex, study type, enrollment, dates),
  summary, registered eligibility text, interventions, a ClinicalTrials.gov
  link, retry on error, Escape/close-button/backdrop close, focus moved to the
  close button, focus trapped on Tab and restored on close.
- `src/components/StatsPanel.tsx` - documents, index version, snapshot date,
  dictionary terms and segments from `/api/v1/stats`, with loading, error and
  retry states.
- `src/components/SafetyBanner.tsx` - the exact statement "Informational and
  educational project. Not a medical device and not medical advice." on the
  page, repeated in the footer.
- `src/lib/snippet.tsx` - snippet renderer that never uses
  `dangerouslySetInnerHTML`: the raw string is split on `<mark>` tags and
  every other fragment becomes a React text node, so only `<mark>` elements
  can ever be created. A `<script>` or `<img onerror=...>` in server text
  renders as literal text.
- `src/lib/format.ts` - status labels, phase labels, days-to-years age
  formatting, sex labels.
- `src/App.tsx` - search state, stale-response cancellation with
  `AbortController`, `aria-live="polite"` result count ("N results for ... in
  X ms"), error and empty states, result list, stats panel, trial dialog.
- `src/index.css`, `src/App.css` - light theme, visible focus ring, skip link,
  4.5:1+ text contrast, responsive down to 320 px.

## Safety wording

- The banner uses the same statement as `SAFETY_STATEMENT` in
  `crates/server/src/lib.rs` and is visible on the page at all times; it is
  not dismissible.
- The detail view says the registry entry and the trial contact are the
  authority, links to the registry and repeats that the project gives no
  medical advice.
- No eligibility wording is produced in v1 (there is no match mode yet), so
  the "never 'you are eligible'" rule has nothing to violate; the footer
  states the project is independent and not affiliated with any company or
  sponsor.

## Accessibility

- Every control has a label; the search form is `role="search"`.
- Keyboard: skip link, native form submit, focusable result actions, modal
  focus trap, Escape to close, focus restoration.
- Result count is announced through `aria-live="polite"`; errors use
  `role="alert"`.
- Status is text + shape glyph, never color alone; focus-visible outlines are
  3 px; text/background pairs were chosen for AA contrast.

## Tests

`cd web && npm test` (vitest 2.1.9, jsdom 25, @testing-library/react 16):

- 4 test files, 11 tests passed, 0 failed.
- `ResultCard.test.tsx` (4): render of title/NCT/status/phase/highlight;
  XSS snippet (`<img onerror>`, `<script>`) escaped while `<mark>` survives;
  "Why this result" toggle opens and closes the term table with
  `aria-expanded`; "View trial details" calls back with the NCT id.
- `App.test.tsx` (3): safety banner visible; Enter submits a search, sends
  `q=breast+cancer&k=10`, renders the result and the live result count;
  opening the detail dialog from a result.
- `TrialDetail.test.tsx` (3): loading then record render (registry link, age
  "18 years and older"); Escape and close button both close; API error shows
  an alert with a retry action.
- `StatsPanel.test.tsx` (1): stats values rendered from the API.

`cd web && npm run lint` (ESLint 9 + typescript-eslint): no errors, no
warnings.

## Build

`cd web && npm run build` (`tsc -b && vite build`, Vite 5.4.21):

```
dist/index.html                   0.68 kB │ gzip:  0.40 kB
dist/assets/index--I5zgUOh.css     7.71 kB │ gzip:  2.36 kB
dist/assets/index-9JkHSz1y.js    157.12 kB │ gzip: 50.73 kB
✓ built in 896ms
```

Hashed asset names change on every build; sizes are for this commit. The
output is a static bundle (`dist/`) that can be served by any static host.

## How to run

```sh
cd web
npm install
npm run dev        # http://localhost:5173, API at http://localhost:8080
```

Point at another API (read at dev/build time by Vite):

```sh
VITE_API_BASE=https://api.example.org npm run build
```

Other scripts: `npm test` (once), `npm run test:watch`, `npm run lint`,
`npm run build`, `npm run preview` (serve `dist/` on port 4173).

The Rust server must be running for live data (`cargo run -p server`, or the
Makefile target) and must allow the dev origin via CORS; without CORS the
browser blocks the requests even though `curl` works.

## Screenshot-friendly description

1. Initial page: "browsPriv" wordmark and tagline, amber safety banner, "Find
   a clinical trial" heading, search field with Search button, five disabled
   filter selects, the line "Enter a search term to see trials.", the index
   statistics panel with five tiles, and the footer with attribution.
2. Results: count line "N results for “breast cancer” in X ms"; each card
   shows the title, an NCT chip, a status badge with glyph and label, phase,
   score, condition chips, the snippet with yellow `<mark>` highlights, and
   the two action buttons.
3. "Why this result" expanded: a table of the query terms with IDF and BM25
   contribution values.
4. Trial detail: a centered modal over a dimmed page with the trial title,
   close button, status row, a facts grid, summary, an open eligibility block
   with the original registry text, and a registry link.
5. Empty search: dashed "No trials matched ..." panel. API failure: red alert
   with the server message.

## Limits and follow-ups

- Filters stay disabled until the API accepts them; sending unknown params
  silently would mislead users.
- `/api/v1/stats` returns no latency histogram (PRD 7.8 asks for one); the
  search latency is shown from `took_ms` instead. Adding the histogram to the
  server is a follow-up.
- Match mode (profile form, grouped eligibility results), the About page and
  saved searches are not in this version.
- No end-to-end test against a live server: the UI tests mock `fetch`.
- `npm audit` reports 6 dev-toolchain advisories (3 moderate, 1 high, 2
  critical in vitest/vite deps); production dependencies report 0
  vulnerabilities and no forced upgrade was applied because it would break the
  pinned Node 18-compatible versions.
- Node 18 is end-of-life; moving to Node 20+ allows Vite 6/7 later.
