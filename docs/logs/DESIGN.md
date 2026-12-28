# Design track T2: header, navigation and hero

- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/App.tsx`, `web/src/App.css`, `web/src/index.css`,
  `web/src/styles/base.css`, the search page and two new components
  (`Hero.tsx`, `PipelineDiagram.tsx`), plus tests. No API, Python or Rust
  changes.
- Depends on T1 (tokens, base layer, fonts, ThemeToggle, rebrand).

## What changed

- Header: wordmark left, quiet text nav centred, theme toggle and one filled
  pill CTA right. The CTA is labelled `Search trials` and links to `#/search`;
  with the pill it is the only filled control in the chrome.
- Hero on the search page: mono eyebrow, two-line display claim, one-line
  lede, one primary button and one secondary link. The primary button moves
  focus to the search field (it does not pretend to submit).
- Schematic under the hero: an elevation of the query pipeline, drawn twice
  (a wide 1160x300 variant and a stacked 360x520 variant) so labels stay
  legible without scaling text down.
- Full-bleed magenta stat band with exactly four measured numbers.
- Search UI markup is unchanged apart from its h1 becoming an h2 (the hero
  owns the page's single h1) and being wrapped in `.container`.

## Tokens used

Colour roles only, from `styles/tokens.css`: `--color-bg`,
`--color-surface`, `--color-surface-2/3`, `--color-text`,
`--color-text-muted`, `--color-text-subtle`, `--color-border`,
`--color-border-strong`, `--color-accent`, `--color-accent-hover`,
`--color-accent-text`, `--color-on-accent`, `--color-on-accent-hover`,
`--color-focus`, plus the warn roles already used by the safety banner.

Type and layout: `--font-display` (Archivo Variable), `--font-mono`
(JetBrains Mono Variable), `--text-display-2/3/4`, `--text-mono-label`,
`--tracking-display`, `--tracking-heading`, `--tracking-label`,
`--weight-black/semibold/medium`, the `--space-*` scale, `--radius-card`
(0), `--radius-control` (4px), `--radius-pill` (999px), `--border-hairline`,
`--layout-max`, `--layout-gutter`, `--measure`, `--duration-fast`,
`--ease-standard`. No new tokens were added.

## Hero copy (chosen)

- Eyebrow (mono, one line at 1024px+, wraps before `SNAPSHOT` on phones):
  `CLINICALTRIALS.GOV · 9,000 STUDIES INDEXED · SNAPSHOT 2026-12-06`
- H1, two structural lines (each `.hero__line` is `display: block`):
  `Search 9,000 trials.` / `Rank in 4.1 ms.`
- Lede (14 words):
  `Full-text search and criterion-level eligibility matching over 9,000 public trial records, built from scratch.`
- Actions: `Search trials` (button, focuses `#trial-search`) and
  `How it works` (link to `#/about`).
- Header CTA: `Search trials` (link to `#/search`).

`Rank in 4.1 ms.` is the slowest measured per-query p50, not a rounded-up
marketing figure. The measured p50 range across queries is 0.3-4.1 ms, quoted
in the schematic fine print as `P50 4.1 MS`.

## The four stat numbers and their sources

All four come from `docs/benchmarks/summary.md`; the underlying log is named
in its source column.

| Value | Caption in the band | summary.md row | Underlying source |
| --- | --- | --- | --- |
| 9,000 | Trials indexed | Index and corpus: 9,000 (API sample, snapshot 2026-12-06) | docs/logs/CP3.md |
| 4.1 ms | P50 query latency | Latency: single-query p50 across queries 0.3-4.1 ms | docs/logs/CP8.md |
| 0.67 | nDCG@10, SciFact (Lucene 0.68) | Retrieval quality: ours 0.6701, Lucene BM25 0.6789 | docs/benchmarks/ours-vs-lucene.md, lucene-baseline.md |
| 96.4% | Negation accuracy, parser v2 | Eligibility parser: 96.0-96.4% | docs/logs/CP14-16-parser-v2.md |

The fourth example figure in the brief, "criteria parsed", is measured
(133,879 criteria from 9,000 records, CP14-16-parser-v2.md:76, also quoted in
docs/about.md), but it is not in `docs/benchmarks/summary.md`. The brief
required summary.md as the source, so the band carries the parser's measured
negation accuracy instead. No number in the band is estimated or rounded
beyond its displayed precision (0.6701 shown as 0.67; 96.0-96.4 shown as the
upper 96.4).

## Schematic

`PipelineDiagram.tsx` draws the pipeline as a technical elevation:
trial records (offset sheets) -> inverted index (posting posts, one accent
filled) -> ranked list (descending bars, rank 1 accent filled) -> verdict
(gate with an accent check and a datum mark), on a ruled ground line with
dimension-style flow arrows and a title block. Hairlines are 1px with
`vector-effect: non-scaling-stroke`; the only fills are the accent fills.

- Wide variant (`viewBox 0 0 1160 300`) at 1024px and up; fine print appears
  at 1280px.
- Compact variant (`viewBox 0 0 360 520`, capped at 26rem) below 1024px; fine
  print is omitted rather than scaled to illegibility.
- Both variants are `<svg role="img">` with `<title>` and `<desc>`, no marker
  ids, so the two can coexist without duplicate-id conflicts.

## Responsive rules

Mobile-first, four explicit widths:

- 360px (base canvas): two-row header (brand + actions, nav on its own row),
  hero display `clamp(2.25rem, 7.4vw, 6rem)`, stat band 2x2, compact
  schematic, no fine print.
- 768px: hero rhythm opens; compact schematic still used.
- 1024px: header becomes one row (`brand nav actions`), wide schematic, stat
  band in one row of four.
- 1280px: schematic fine print shown; display type at its 6rem cap.

`body { overflow-x: clip }` guards full-bleed surfaces without creating a
scroll container (sticky header keeps working). The hero uses
`min-height: calc(100dvh - 8.5rem)` (9rem at 768px+) to fill the first screen
below the sticky header and the safety banner, so the headline and CTAs are
visible without scrolling.

## Accessibility

- Landmarks: top-level `header`, `nav aria-label="Main"`, `main#main`,
  `footer`. Skip link is still the first tab stop.
- One h1 on the search page (the hero claim); the search section heading is
  now an h2 and still named "Find a clinical trial".
- Focus: global `:focus-visible` ring from tokens; the hero button and header
  links inherit it.
- axe: zero violations in dark and light (`App.test.tsx` for the whole page,
  `Hero.test.tsx` for the hero), through the existing `jest-axe` helper.
- Contrast, measured on the rendered page from computed colours (WCAG 2.x
  relative luminance), both themes:
  - magenta band labels and values (ink #0a0a0c on #ff2d78): 5.56:1
  - header CTA and hero primary button: 5.56:1 (6.80:1 on hover #ff5c96)
  - nav link on the header surface: 17.53:1 (dark and light)
  - lede and eyebrow: 7.94:1 dark, 6.81:1 light
  All pass AA for normal text; the tokens test continues to gate the same
  pairs in both themes.
- jsdom cannot compute layout, so layout-dependent checks are asserted in
  `styles/layout.test.ts` against the stylesheet (one-row header at 1024px,
  2x2 -> 4-up stat band, schematic swap, `overflow-x: clip`, dvh hero). The
  geometry itself was verified in a real browser at 1536x702, 1280x900 and
  360x800: two line boxes per headline, CTA bottom 597 < 702 (desktop) and
  669 < 800 (mobile), `scrollWidth == clientWidth` at 360px.

## Verification

- `npm run lint` -> clean.
- `npm test` -> 23 files, 163 tests passed (was 143; +20: 7 hero, 8
  stylesheet contracts, 4 app/header/theme-axe, 1 hero CTA focus).
- `npm run build` -> green (`tsc -b` + Vite).
- Manual browser check of dark and light, desktop and 360px, including the
  stat band's rendered colours; dev/preview servers were stopped afterwards.

# Design track T3: search page - result entries, filter rail and stat strip
- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/index.css`, `web/src/App.css`, `web/src/api.ts`,
  `web/src/test/helpers.ts`, the search page and its components
  (`SearchPage`, `ResultCard`, `Filters`, `AdvancedOptions`, `StatsPanel`),
  two new components (`ResultsHeader.tsx`, `ResultsSkeleton.tsx`) and two new
  test files. No server, Python or Rust changes.
- Depends on T1 (tokens, base layer, fonts, ThemeToggle, rebrand) and T2
  (header, hero, schematic, stat band).
## What changed
- Result entry (`ResultCard`): a grid row with a mono gutter (rank and NCT
  id), a display title clamped to two lines, a mono metadata line
  (status chip, phase, conditions, score), the snippet with `<mark>` as an
  accent-soft fill under an accent rule, and the actions as underlined mono
  micro-labels. Entries are separated by 1px rules - each row has
  `border-top`, the list closes with a `border-bottom`; no background,
  radius or shadow. Without a `rank` prop the gutter shows the id alone, so
  the component still renders standalone.
- Why-panel: the quiet disclosure keeps its `aria-expanded`/`aria-controls`
  toggle and opens a small mono table, `term | field | contribution`, on
  hairlines. The reranker subsection and its wording are unchanged.
  `api.ts` now types the fields the server already sends
  (`field`, `tf`, `weight`) as optional, because the export path and older
  fixtures omit them; the field cell falls back to an em dash.
- Filter rail: the filters are an `aside` before the results column, ruled
  and sticky at 1024px+. Below 1024px the rail stacks above the results and
  the control group is one horizontal scroll-snap row (`scroll-snap-type: x
  mandatory`, 11rem items). Every existing control and behaviour is kept:
  five fields, clear, advanced toggles, copy link, query debug.
  `Filters` gained `showActiveSummary` (default `true`): the search page owns
  the active-filter summary in the results header, standalone uses keep the
  inline list and the clear action.
- Results stat strip (`ResultsHeader`): a mono `Results` label, the count in
  Archivo black display type in the accent, a mono trial/trials unit,
  `took_ms` as a mono readout, the sort select inline (moved out of Advanced
  options; same `search-sort` id and "Sort by" label), and the active filters
  as removable mono pill chips with `Remove filter: <label>: <value>`
  accessible names. The full sentence `N result(s) for "q" in T ms` remains
  the polite live region's text (visually hidden once settled), so a screen
  reader hears count, query and latency exactly once.
- States: zero results is a ruled block with a `No matches` mono label and
  the existing sentence; loading is three card-shaped skeleton rows (mono
  gutter, title, meta and snippet lines) in an `aria-hidden` block while the
  live region says "Searching…"; errors are a hairline-left rule with a mono
  label instead of a filled box.
- Index statistics: a ruled stat strip - mono labels, display numbers with
  tabular figures, the corpus size as the one accent figure, the snapshot
  date in mono so it never wraps mid-value, and the latency percentiles and
  histogram in mono (bars in `--color-text-subtle`, square corners).
## Tokens used
Colour roles only: `--color-bg`, `--color-surface`, `--color-surface-2`,
`--color-text`, `--color-text-muted`, `--color-text-subtle`,
`--color-border`, `--color-border-strong`, `--color-accent`,
`--color-accent-soft`, `--color-accent-soft-border`, `--color-accent-text`,
`--color-on-accent`, the success/warn/danger triples for the status tones,
`--color-danger`. Type and layout: `--font-display` (Archivo Variable),
`--font-mono` (JetBrains Mono Variable), `--text-display-3/4`,
`--text-heading`, `--text-small`, `--text-mono-label`,
`--tracking-display/heading/label`, `--weight-medium/semibold/bold/black`,
the `--space-*` scale, `--radius-card` (0), `--radius-control` (4px),
`--radius-pill` (999px), `--border-hairline`, `--layout-max`,
`--layout-gutter`, `--measure`, `--z-dropdown`, `--duration-fast`,
`--ease-standard`. No new tokens were added.
## Behaviour adjustments
1. Sort moved from the Advanced options disclosure to the results header.
   The control keeps its `search-sort` id and "Sort by" label, and changing
   it still re-runs the search with the same `sort` parameter.
2. The active-filter list moved from the filter fieldset to the results
   header as removable chips. The rail keeps "Clear filters"; selecting a
   control still re-searches, and removing a chip re-searches with that one
   field reset. No filter behaviour changed.
3. The card no longer prints `Phase: Phase 2`: `formatPhase` already returns
   "Phase 2", so the metadata line reads `Phase 2` once. The existing
   `/Phase 2/` assertions still cover it.
4. While a search is in flight the list shows skeleton rows instead of the
   previous response; the live region keeps announcing "Searching…".
5. The results header is a `div`, not a `header`: a `header` inside `main`
   is mapped to the banner landmark by the accessibility tree
   implementation the tests use, which gave the page two banners.
6. The rail is `position: sticky` with `max-height: calc(100dvh - 7rem)` and
   `overflow-y: auto` at 1024px+, because a rail taller than the viewport
   would pin its top and put its own lower controls out of reach.
7. A failed rerank still turns the toggle off and keeps its status hint; the
   hint now lives in the rail under the advanced disclosure.
## Data contract
The card renders only fields the API returns: `nct_id`, `title`, `status`,
`phase`, `conditions[]`, `snippet` (only `<mark>` survives the existing
`renderSnippet` parser), `score`, and
`explanation { terms[] {term, field, idf, tf, contribution, weight},
reranker? }`. The why table uses `term`, `field` and `contribution`; `idf`,
`tf` and `weight` are typed but not shown, keeping the disclosure small.
## Responsive rules
Mobile-first, reusing the T2 breakpoints:
- Base/360: one column; rail above results; filter controls in a scroll-snap
  row; card gutter inline above the title; stat strip wraps 2-up.
- 768: results header splits into count/sort columns with the chips below;
  the card becomes an 8.5rem gutter plus body.
- 1024: `.search-layout` is `minmax(0, 17rem) minmax(0, 1fr)`; the rail is
  sticky and its controls stack in one column; snap is switched off.
- 1280: unchanged from T2 (display type at full size).
## Accessibility
- axe: zero violations on the search page with results, chips and the sort
  control in dark and light (`SearchPageRedesign.test.tsx`); the existing
  whole-app axe tests in both themes still pass.
- Status keeps its shape glyph and its text, so meaning never rests on colour
  alone; the chip is a mono pill using the gated tone pairs.
- The visible count and latency figures are decorative (`aria-hidden`); the
  live region carries the complete sentence.
- Each chip is a button named `Remove filter: Status: Recruiting`; the sort
  label is associated with its select; the rail is one labelled
  complementary landmark; the why table has a caption and scoped headers.
- Contrast comes from token pairs gated at AA by `tokens.test.ts`; the
  snippet mark is `--color-text` on `--color-accent-soft`.
- Manual browser check in Brave at 1536x702 and emulated 360x800, dark and
  light, against a throwaway fixture API on :8080. Verified: two-column rail
  and sticky behaviour, chips removing a filter, the why table, skeleton
  geometry, stat-strip wrapping, and no horizontal overflow at 360px. The
  fixture and preview servers were stopped and the tab closed afterwards.
## Verification
- `npm run lint` -> clean.
- `npm test` -> 25 files, 176 tests passed (was 163; +13: 9 search-page and
  card tests, 4 stylesheet contracts).
- `npm run build` -> green (`tsc -b` + Vite).

# Design track T4: trial detail - specification sheet and eligibility schematic
- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/components/TrialDetail.tsx`, its new test file,
  `web/src/App.css` (the sheet, states, parsed-criteria and print rules) and
  one new stylesheet test. No server, Python or Rust changes.
- Depends on T1 (tokens, base layer, fonts), T2 (display/mono pairing,
  schematic language) and T3 (ruled entries, states).
## What changed
- The dialog is now a flat technical sheet: square corners, a 1px frame, no
  shadow, a mono kicker with one magenta datum square, the trial title in
  Archivo display type and the close control as a 4px hairline square.
- Two-column drawing at 1024px+: a 19rem `Specification` column on the left
  (mono uppercase keys, mono values on hairline rows) separated from the
  content column by a vertical hairline, and the summary/description prose at
  `--measure`. Below 1024px the columns stack; the spec table keeps its key
  and value columns.
- Eligibility schematic: the registered `eligibility_text` is rendered as a
  figure in mono, and every parsed criterion span carries a 1px magenta
  underline with a superscript 2-digit number. Unparsed remainder stays plain
  text. The numbered `ol` below shows the same numbers in a mono accent
  gutter, the kind and polarity as 999px mono chips, the confidence as a mono
  `confidence 0.90` chip, and the criterion text. Both views are capped at
  the server's 500 criteria. A three-row legend explains the underline,
  polarity and confidence chip.
- Footer: `Official registry entry` as a magenta-ruled block around the
  existing `View on ClinicalTrials.gov` link (unchanged href and accessible
  name), then the safety note. The registry statement uses the record's own
  `safety` field when present and the fixed no-medical-advice sentence
  otherwise.
- States: the loading state is a sheet-shaped skeleton (six spec rows plus
  title, prose, source-pane and list bars) behind the existing
  `Loading trial ...` status; a 404 gets its own `Record not found` block with
  the raw API message, a `Return to results` link to `#/search` and
  `Try again`; any other failure keeps the danger-ruled error block with
  `Try again`.
- Print stylesheet at the end of App.css: `@page` margins, white background,
  black text, header/nav/footer/skip link/safety banner hidden, the sheet
  returned to the document flow, the page behind a sheet hidden
  (`body:has(.modal-backdrop) main`), borders and chips forced black, scroll
  boxes expanded, list rows `break-inside: avoid`, and external links printed
  as `label (url)`.
## Data contract
The specification column renders only fields `GET /api/v1/trial/{nct_id}`
returns: `nct_id`, `status`, `phase`, `study_type`, `enrollment`, the
`min_age`/`max_age` pair, `sex`, `conditions[]`, `countries[]`,
`last_update_date` and `snapshot_date`. A row exists only when its field is
present; the tests assert the minimal record produces none of the optional
rows. The brief also names start/completion dates and sponsor class: the
endpoint has neither, so neither appears. The schematic uses
`eligibility_text`, `eligible_criteria[]` (`id`, `polarity`, `kind`,
`confidence`, `text`, byte `span`) and `safety`; `description` and
`interventions[]` are rendered when present.
## Tokens used
Colour roles only: `--color-bg`, `--color-surface`, `--color-surface-2`,
`--color-text`, `--color-text-muted`, `--color-text-subtle`,
`--color-border`, `--color-border-strong`, `--color-accent`,
`--color-accent-text`, `--color-scrim`, the success and danger triples, and
`--color-danger` for the error rule. Type and layout: `--font-display`,
`--font-mono`, `--font-features-mono`, `--text-heading`, `--text-small`,
`--text-mono-label`, `--tracking-display/heading/label`,
`--weight-medium/semibold/bold`, the `--space-*` scale, `--radius-card` (0),
`--radius-control` (4px), `--radius-pill` (999px), `--border-hairline`,
`--border-hairline-strong`, `--layout-max`, `--measure`, `--z-modal`. No new
tokens were added.
## Behaviour adjustments
1. The `As registered` disclosure is always open: the registered text is the
   source of truth and the schematic depends on it, so there is no summary
   control to collapse it.
2. A 404 is distinguished from other failures through `ApiError.status`; the
   message text is still shown verbatim, so the old alert assertion holds.
3. The dialog header and footer are `div`s, not `header`/`footer`: as
   descendants of non-sectioning elements they were mapped to the banner and
   contentinfo landmarks, giving the page duplicates whenever the dialog was
   open. This is the same mapping issue T3 hit with the results header.
4. The status badge stays in the spec column rather than being repeated in
   the sheet header, so status is stated once.
## Responsive rules
Mobile-first, reusing the T2/T3 breakpoints:
- Base/360: full-screen sheet (the backdrop changes to `display: block` so a
  tall sheet can never centre above the viewport), one column, spec table
  full width, legend rows stacked.
- 768: legend splits into a mono label column and explanation column.
- 1024: `.trial-sheet__body` is `minmax(0, 19rem) minmax(0, 1fr)` with a
  vertical hairline on the spec column; the skeleton mirrors the columns.
- 1280: unchanged.
## Accessibility
- axe: zero violations in dark and light for the loaded sheet
  (`TrialDetailRedesign.test.tsx`) and for the whole app with the dialog open
  (`App.test.tsx`); the existing whole-app axe tests still pass.
- The dialog keeps `role="dialog"`, `aria-modal`, the title as its accessible
  name, the focus trap and Escape handling. The close button is still the
  first tab stop and the registry link the last, which the existing tests
  assert.
- Numbered underlines carry `data-criterion`; the list is an `ol` named by the
  `Parsed criteria (n)` heading. The superscript numbers are `aria-hidden`
  decoration, so the registry text is read as text and the structured list
  carries the metadata in words (kind, polarity, `confidence 0.90`).
- Polarity uses the success/danger token triples plus the words Inclusion and
  Exclusion; confidence is text, never colour alone.
- The spec column is a named `region`; prose sections are named sections;
  headings run h2 (title), h3 (spec/summary/description/eligibility/
  interventions), h4 (parsed criteria, legend).
- Manual browser check at 1536x702 and 390x844, dark and light, against a
  throwaway fixture API on :8080: two-column geometry with the divider,
  underline/list numbering at 01-06, chips, legend, registry block and the
  mobile full-screen flow. Print was checked with the browser's print media
  emulation: no chrome, white sheet, black rules,
  `View on ClinicalTrials.gov (https://clinicaltrials.gov/study/NCT01234567)`
  expanded, no stray spec divider. The not-found and skeleton states are
  covered by the component tests, not by the manual pass. The fixture and dev
  servers were stopped and the tab closed afterwards.
## Verification
- `npm run lint` -> clean.
- `npm test` -> 27 files, 193 tests passed (was 176; +17: 11 detail-sheet
  tests, 6 stylesheet contracts).
- `npm run build` -> green (`tsc -b` + Vite).

# Design track T5: match page - profile spec sheet, extracted fields and grouped verdicts

- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/components/MatchPage.tsx`,
  `web/src/components/MatchResultCard.tsx`, `web/src/App.css` and two new test
  files (`components/MatchPageRedesign.test.tsx`,
  `styles/matchLayout.test.ts`). `SuggestInput.tsx` is unchanged. No server,
  Python or Rust changes.
- Depends on T1 (tokens, base layer, fonts), T2 (display/mono pairing), T3
  (ruled entries, states) and T4 (specification sheet, criterion chips).

## What changed

- Layout: one ruled sheet split into a profile column and a results column at
  1024px (`minmax(0, 27rem) minmax(0, 1fr)`); below that the columns stack in
  reading order, form first. The page header is a mono `Match` kicker, a
  display h1 and one lede that repeats the allowed uncertainty wording.
- Profile form as a spec sheet: four numbered fieldsets (`01 About the
  profile`, `02 Conditions and medications`, `03 Laboratory values`,
  `04 Notes`) with mono uppercase legends, a hairline under every row and
  4px controls. Age, sex, ECOG and pregnancy are single-line rows (mono label
  left, control right). Conditions and medications keep the existing
  `SuggestInput` autocomplete and gain a chip strip that mirrors the
  comma-separated value; each chip removes its entry on click. Labs are ruled
  add/remove rows with the same labels and behaviour. Notes keep the on-blur
  extraction and gain a `Never stored` privacy line.
- Extracted-fields editor: a ruled table with Field, Value, Confidence and
  Actions. Each field cell carries the source text as a mono `code` line, the
  value keeps its typed editor (`ExtractedEditor`), the confidence is a 999px
  chip and Remove drops the row. Extraction still runs on notes blur and
  explicit form values still win on submit.
- Verdict panels: three stacked `section`s, one per group. Each has a mono
  kicker (`Verdict 01 / few unknowns`), a display-type count (`01`, `02`, ...)
  and a display h2 whose accessible name keeps the old `Likely eligible (1)`
  form through a visually hidden suffix. A status flag pairs a glyph with
  words (`✓ No criterion counts against this group`, `?` for unknowns, `×` for
  violated criteria), so the group status is unambiguous without colour. The
  server wording appears once per panel. Results are hairline rows, not cards:
  registry id, violated and unknown as mono figures, display title, and the
  existing Show/Hide criteria disclosure. Expanded criteria show id, kind,
  result glyph and word, `confidence 0.90`, the profile field, the criterion
  text and the reason. Unknown criteria remain in their own named region.
- Legend: a visible `How to read this` block explains Satisfied, Violated and
  Unknown, then the false-exclusion bias: an unknown criterion never excludes a
  trial, and a trial with unknowns is shown in possibly eligible instead of
  being hidden on missing information.
- States: empty before submit (`No results yet.`), a three-panel loading
  skeleton with a `role="status"` line, the no-results block plus the three
  empty groups, and the API error block in the results column. Client-side
  validation errors stay in the form beside the submit button.
- Safety: the content warning is visible before the first profile field and
  now reads as a danger-ruled notice built from theme tokens. The page never
  says "you are eligible"; the only affirmative sentence is the server's
  `may be eligible based on the information provided`, repeated verbatim in
  every panel, and every panel carries the server safety statement. The
  profile is described as processed in memory and never stored.

## Data contract decision: polarity

The brief asks each criterion to show polarity, but `POST /api/v1/match` sends
`explanation: [{line, text, kind}]` only: the server does not put the rule's
inclusion/exclusion polarity on the wire. The page therefore does not invent
it. It shows the fields the response does carry (kind, result, confidence,
profile field, criterion text, reason). Polarity is shown where the API
actually provides it: the trial detail sheet from `GET /api/v1/trial/{nct_id}`
(T4) renders `eligible_criteria[].polarity`. Adding polarity to match would
need a server DTO change in `crates/server/src/matching.rs`, outside this
track and outside web/**.

## Tokens used

Colour roles only: `--color-bg`, `--color-surface`, `--color-surface-2`,
`--color-text`, `--color-text-muted`, `--color-text-subtle`,
`--color-border`, `--color-border-strong`, `--color-accent`,
`--color-accent-text`, `--color-accent-soft`, `--color-danger`, and the
success/warn/danger surface and border triples (glyph and chip tints only).
Type and layout: `--font-display`, `--font-mono`, `--font-features-mono`,
`--text-display-3/4`, `--text-heading`, `--text-small`,
`--text-mono-label`, `--leading-display/heading/body/mono`,
`--tracking-display/heading/label`, `--weight-regular/medium/semibold/bold`,
the `--space-*` scale, `--radius-card` (0), `--radius-control` (4px),
`--radius-pill` (999px), `--border-hairline`, `--border-hairline-strong`,
`--layout-max`, `--measure`. No new tokens were added.

## Behaviour adjustments

1. The API error moved from the form into the results column, where the other
   result states live. There is still a single `role="alert"`; client
   validation errors remain in the form, so `findByRole('alert')` stays
   unambiguous.
2. The per-entry safety line was removed from the expanded criteria panel: the
   same statement is already shown once at the bottom of every verdict panel,
   and repeating it inside each row only added noise.
3. The verdict panel count is a decorative display figure (`aria-hidden`); the
   accessible name of the heading still carries `(n)`, which keeps the existing
   heading queries and screen-reader count intact.

## Responsive rules

Mobile-first:
- 360/base: one column, spec rows stack (`match-row` single column), lab rows
  use two columns with the name full width, chips wrap, legend rows stack,
  panel count drops to display-4.
- 768: legend becomes a two-column definition list (mono term column,
  explanation column).
- 1024: two-column sheet with the 27rem profile column; the results column
  takes the rest.
- 560 and below: the extracted table scrolls horizontally rather than
  overflowing the page.

## Accessibility

- axe: zero violations in dark and light with the profile sheet, legend and an
  expanded verdict row (`MatchPageRedesign.test.tsx`), plus the existing
  initial-form, error, empty-results and extracted-panel axe tests.
- Landmarks/headings: one h1, verdict panels as h2, result titles as h3 and
  criteria sub-headings as h4. Form groups are fieldsets with legends; the
  visible legend index is aria-hidden and followed by a space so the group
  name reads naturally.
- Result count is a polite live `role="status"`; the loading line is also a
  status. Both loading and empty states are text, not colour.
- Verdict status is text plus glyph; the glyph is aria-hidden and the words
  carry the meaning. The criterion result badge keeps its word and adds an
  aria-hidden glyph. Confidence is text in a chip, never colour alone.
- Chips are buttons with per-entry names (`Remove condition breast cancer`);
  the input keeps its own label and value.
- The extracted table keeps a visually hidden caption and column headers; the
  source is a `code` line inside the field cell.

## Manual browser check

Checked the built app at 1526x646 in dark and light and at 390x844 (mobile)
against a throwaway Windows stub on port 8090 (port 8080 was already occupied
by another process): two-column geometry at 1526 (432px profile / 592px
results), single column at 390, chips and their remove controls, the extracted
table with confidence chips after a notes blur, the legend, the three panel
counts/flags, a criterion expansion and the unknown sub-group. The stub and
the browser tab were closed afterwards.

## Verification

- `npm run lint` -> clean.
- `npm test` -> 29 files, 207 tests passed (was 193; +14: 9 match-page
  redesign tests, 5 stylesheet contracts).
- `npm run build` -> green (`tsc -b` + Vite).

# Design track T6: About page and index statistics - measured in the open

- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/components/AboutPage.tsx`,
  `web/src/components/StatsPanel.tsx`,
  `web/src/components/ArchitectureDiagram.tsx`, `web/src/App.css`, the
  redesign tests (`AboutPage.test.tsx`, `AboutPageRedesign.test.tsx`,
  `ArchitectureDiagram.test.tsx`, `StatsPanel.test.tsx`) and a new stylesheet
  contract (`styles/aboutLayout.test.ts`). No server, Python or Rust changes.
- Depends on T1 (tokens, base layer, fonts), T2 (display/mono pairing), T3
  (ruled entries, stat strip), T4 (spec-sheet details, print) and T5 (verdict
  panels, danger notice). The About page and the search-page statistics now
  read as the same product.

## What changed

- About page: a display masthead (`TRIALSCOPE / ABOUT`, a black-weight
  `About TrialScope` h1, one display statement and a measured lede), then
  seven ruled sections. Each section has a fixed mono label column
  (`01 / What it is` ... `07 / Limits`) beside a reading column at 840px and
  above; below that the label stacks over the content. The old boxed section
  headings are gone. Privacy moved under Safety; the ClinicalTrials.gov and
  API links moved under Data; Search/Match links stay with the data block.
- Where it loses: the section opens with a 2px accent rule, a display-size
  argument and a 2x2 ruled ledger. Four peer comparisons: TREC CT 2021 shipped
  weighting (+0.0706, p=0.0024; 0.4349 vs 0.3644), TREC CT 2021 equal weighting
  (-0.0302, p=0.0236; 0.3342 vs 0.3644), nfcorpus (-0.0122, p=0.0103, Holm
  0.0515; 0.3096 vs 0.3218) and scifact (-0.0074, p=0.338; 0.6715 vs 0.6789).
  The lede states the cause in one sentence: the win is the duplicate-term
  policy, not a better BM25 formula; at equal weighting the engine is behind.
- Measured table: one ruled table with five `<tbody>` row groups (Retrieval,
  Latency, Memory and index, Eligibility parser, Tests at v1.1), a mono
  uppercase head, metric row headers, mono tabular values and mono source
  paths. 35 measured rows. The table wrapper is a focusable, named scroll
  region. The caption names `docs/benchmarks/summary.md` as the source of
  record; the note records the reranker pre-duplicate-term caveat and that
  test counts are a v1.1 snapshot.
- Architecture diagram: redrawn as a schematic. Square unfilled nodes with
  1px strokes, mono detail lines, left-aligned display labels, open hairline
  arrows, a dotted offline enclosure and a title block. Only the Query server
  node carries an accent fill (its 5px square). The duplicate `FIG. 02`
  label inside the SVG was removed; the page owns the figure label. The SVG
  keeps `role="img"`, a `<title>TrialScope architecture</title>` and now a
  `<desc>` carrying the full pipeline sentence. 10 nodes and 8 arrows are
  unchanged in structure, so the offline loop stays visually separate.
- Index statistics: one ruled strip with an `INDEX / CURRENT` mono kicker,
  a display h2 and five hairline-divided figures (trials, terms, segments,
  version, snapshot). Trials is the one accent number; version and snapshot
  are mono labels. Latency is a four-cell mono percentile row over a small
  technical bar chart: hairline baseline, two faint horizontal rules, one
  accent peak bar, axis ends (`0 ms` to `<= 100 ms`) and a visible
  `Text summary` caption that repeats the percentiles and per-bucket counts.
  Zero requests keeps the percentiles at 0.0 ms and replaces the chart with
  `No requests measured yet.` (no image role, no bars).

## Data contract: summary.md is the source of record

- Every metric, value and source string in the measured table is copied
  verbatim from `docs/benchmarks/summary.md`.
  `AboutPageRedesign.test.ts` reads that file at test time, normalises
  whitespace and asserts all 105 table cells (35 rows x metric/value/source)
  appear in the source. Changing a figure without updating the summary fails
  the test.
- The T6 brief quoted the nfcorpus gap as p=0.0026. The authoritative
  summary's post-analyzer-unification row is `-0.0122 [-0.023, -0.003],
  p=0.0103 (Holm 0.0515: not significant after correction)`. The page states
  that current row as the result and keeps `-0.0126 (p=0.0026)` only in a
  labelled "Re-baseline note" as the superseded pre-unification history
  (ours-vs-lucene.md, wave 1). It is the one number on the page that is not
  in summary.md, and it is explicitly marked as not current.
- Numbers used, by summary.md section:
  - Retrieval quality: 0.3096, 0.3218, 0.6715, 0.6789; -0.0122/p=0.0103/
    Holm 0.0515, -0.0074/p=0.338; +0.0339 +/- 0.0266 (t = 2.85), no gain,
    -0.0979; TREC 0.4349, 0.3342, 0.3644, +0.0706/p=0.0024,
    -0.0302/p=0.0236, +0.1110/p=0.0163, +0.0317/p=0.0055; setup 375,580
    documents / 75 queries / 35,832 judgments.
  - Latency: 0.3-4.1 ms, 8.0 ms (measured 7.98), 0.58 ms, 25.50 ms
    (was 118.75).
  - Index and corpus: 9,000 (snapshot 2026-12-06), 24.3 MB / 20.7 MB
    (21.2 / 17.4 with the splitter), +17.4% (was +21.3%), 102 MB, 469 MB
    (was 1,381), ~2.8 GB linear / ~1.45 GB power fit.
  - Eligibility parser: 0.778, 0.789, 96.0-96.4%, 0.49, 0.013-0.022
    (LLM-proxy labels).
  - Test suites: Rust 323 (plus ignored 100k differential), Python 352,
    Web 139 at v1.1.

## Tokens used

Colour roles only: `--color-bg`, `--color-surface` (no fills), `--color-text`,
`--color-text-muted`, `--color-text-subtle`, `--color-border`,
`--color-border-strong`, `--color-accent`, `--color-accent-text`,
`--color-danger`. Type and layout: `--font-display`, `--font-mono`,
`--font-features-mono`, `--text-display-3/4`, `--text-heading`,
`--text-small`, `--text-mono-label`, `--leading-display/heading/body/mono`,
`--tracking-display/heading/label`, `--weight-regular/medium/semibold/bold/
black`, the `--space-*` scale, `--radius-card` (0), `--radius-control` (4px),
`--border-hairline`, `--border-hairline-strong`, `--layout-max`, `--measure`.
No new tokens, no gradients, no shadows.

## Behaviour adjustments

1. The About page now uses `<article>` with one h1 and seven labelled
   `<section>`s. The `header` wrapper was changed to a `div` because a second
   `<header>` made Testing Library see two `banner` landmarks beside the site
   header, breaking an existing App test.
2. Architecture lost its inner `FIG. 02 / SYSTEM` text; the page's
   `.about-figure__label` owns that label, so the figure is not numbered twice.
3. The stats panel's `header` was changed to a `div` for the same landmark
   reason; the h2 keeps the `Index statistics` accessible name and the
   `latency` h3 keeps `Request latency`.
4. The histogram caption says "Observations per bucket", not "cumulative":
   the stored buckets are cumulative, but each bar and caption number is the
   per-bucket difference the chart draws.

## Responsive rules

Mobile-first:
- 840 and below: About sections stack (mono label above the h2); the 2x2 loss
  ledger becomes one column at 720.
- 760 and below: the stats strip becomes a 2-column grid; vertical rules stay
  between columns and disappear on each row's first item.
- 560 and below: About link rows stack; long loss comparisons wrap anywhere.
- The measured table keeps a 46rem minimum and scrolls horizontally inside
  its focusable region rather than overflowing the page.

## Accessibility

- axe: zero violations in dark and light for both the About page
  (`AboutPageRedesign.test.tsx`) and the loaded stats panel
  (`StatsPanel.test.tsx`), in addition to the existing page-level axe suites.
- About: one h1; seven labelled region sections; the loss ledger uses h3
  headings and readable figures, never colour alone; the notice pairs the
  danger rule with the full safety wording; the independence statement is a
  text pull-quote.
- Table: visible caption, column headers, `scope="row"` metric headers and
  `scope="rowgroup"` group headers; the horizontal scroll region has a name
  and is keyboard focusable.
- Diagram: one image role, title, desc and visible labels. Node geometry is
  hidden through the image role; the offline group keeps the words "not on
  the request path".
- Stats: the chart is one image with an accessible percentile name and
  `aria-describedby` pointing at the visible text summary; the zero state is
  text only and exposes no image; the accent bar is decorative, not the only
  carrier of any value.

## Manual browser check

Served the production build from Windows `localhost:5199` (a small static
server) with a throwaway stats stub on `:8080`, and checked at 1526x646 in
dark and light: the About masthead, the loss ledger figures, the measured
table, the system schematic and the stats strip/histogram. The hero, section
labels, hairline density and mono figures match T3-T5; the histogram peak is
the only accent fill; long values wrap without page overflow. The static
server, stats stub, WSL dev server and the browser tabs were stopped and
closed afterwards.

## Verification

- `npm run lint` -> clean.
- `npm test` -> 31 files, 222 tests passed (was 207 at T5; +15: About
  redesign contracts, table traceability, stats summary/axe and stylesheet
  contracts).
- `npm run build` -> green (`tsc -b` + Vite).

# Design track T7: responsive, motion and delivery pass across every page

- Date: 2026-12-09
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/index.css`, `web/src/App.css`, `web/src/styles/base.css`,
  `web/index.html`, `web/vite.config.ts`, four JSX files (App, SearchPage,
  TrialDetail, plus the one SearchPageRedesign assertion the landmark change
  moves) and a new stylesheet contract (`web/src/styles/responsive.test.ts`).
  No server, Python, Rust or data changes. `crates/` and `data/` untouched.
- Depends on T1-T6. No new dependency: the motion layer is CSS, and the audit
  tooling was a throwaway script (Chrome DevTools Protocol over the installed
  Chrome, no npm package).

## Method: a real browser, not jsdom

jsdom cannot compute layout, so the audit ran against the production build in
headless Chrome (Windows Chrome, driven over CDP by Node 26), with the built
app served from WSL (`python3 -m http.server`). A script installed with
`Page.addScriptToEvaluateOnNewDocument` replaced `fetch` before the app bundle
ran, so the pages rendered with realistic volume: 6 search hits with a
250-character title, 3 match groups with 6-8 criteria each, a 14-criterion
trial record with long eligibility text, and the 5-figure stats strip with a
latency histogram. Nothing was stubbed inside the app itself.

For every route x width (4 x 7 = 28 measurements) the audit recorded:
`documentElement.scrollWidth` against `innerWidth`; every element whose box
crossed the viewport edge (excluding descendants of intentional scroll
containers); every `nowrap` box whose content was wider than its box; every
interactive element under 24 x 24; and the computed grid template of each
landmark layout. It then pressed Tab 33 times with real key events and
recorded the focus ring and on-screen state of each stop.

## Breakpoint matrix

The ladder is mobile-first. "Holds" below means: no page-level horizontal
scroll, no clipped text, no control under 24px, focus reachable at every stop.

| Width | Header | Hero / stat band | Search page | Match page | Trial sheet | About / stats |
| --- | --- | --- | --- | --- | --- | --- |
| 360 | Two rows: brand + actions, nav row below; nav 328/328 | Hero fills `100dvh - 8.5rem` (504px at 360x640: h1 bottom 432, CTA 590); stat band 2x2, 159px cells | Search field stacks, button full width; filters 2x2 grid (153px cells) instead of a 928px scroll row; results header one column | Form one column; extracted editor is a card per field; verdicts stacked, 318px | Full-height sheet, 360px wide, spec table single column | Long-read single column; 35-row table scrolls in a named region (608px at 12px); loss ledger 1 column |
| 390 | Same, 358/358 | 504-708px hero; stat band 2x2, 174px | Filters 2x2 (168px) | Same as 360 | 390px sheet | Same |
| 768 | Two rows, 707/707 | Hero opens (`100dvh - 9rem`); stat band 2x2, 341px | Filters become the scroll-snap row (928px in 707, partial next control visible); results header splits count/sort | Form rows become label + field (160px + rest); extracted table is a real table again; verdicts stacked | 736px sheet, two columns from 1024 only | Label column stacks (<=840); loss ledger 2 columns 341px each |
| 1024 | One row: brand, centred nav, actions; 57px tall | Hero 756px; stat band 4 across, 218px | Rail is a sticky 272px column; results 632px; filters stack | Profile 432 + verdicts 464 | Two columns: 19rem spec + record | Label column 176px + 736px body; table fits exactly |
| 1280 | Same | 250px stat cells | Results column 760px | Verdicts 592px | Sheet 1152px | Body 864px |
| 1536 | Same | Stat band 4 across | Sheet widens to 78rem (1248px); results 856px | Same, 592px | Sheet still 1152px (reading measure) | Body 864px; **stats strip returns to 5 columns** (171px cells) |
| 1920 | Same | 4 across, 1152-1344px band | Sheet widens to 84rem (1344px); results 952px | Same | Same | Body 864px; 5-col stats, 190px cells |

Rules that implement the ladder (all in the shipped CSS, all covered by
`styles/responsive.test.ts`):

- `.container` 72rem, widened to 78rem at 1536 and 84rem at 1920. The dialog
  keeps `min(var(--layout-max), 100%)`, so the page grows while the spec
  sheet stays at a reading measure.
- `.filter-grid`: flex scroll-snap row by default, 2x2 grid at <=560.
- `.extracted-table`: a real table from 561px, a per-field card grid at <=560
  (label + source, confidence + Remove, full-width editor).
- `.stats-strip`: 5 columns, 3 columns at <=1535, 2 columns at <=639, with the
  hairline/border reset per row so the rules stay correct at every count.
- `.measured-table`: 46rem at >=561, 38rem at 12px at <=560, with wrapping
  source paths; the wrapper keeps `overflow-x: auto` and `tabindex="0"`.
- `.about-section` 11rem label column, single column at <=840; `.loss-grid`
  2 columns, single at <=720.

## What the audit found and what changed

Measured before -> after (all 28 route x width rows):

1. **Match form 29px past the sheet at 360.** Once the extracted-fields panel
   rendered, the form measured 357px inside a 318px column and the page
   scrolled horizontally by 23px. Cause: the form is a grid item with
   `min-width: auto`, so the extracted table's min-content width propagated
   up. Fix: `min-width: 0` on `.match-form` and `.extracted-panel`; the table
   then scrolls or reflows on its own. Now 318px, overflow 0.
2. **Extracted editor unusable at 360.** Four columns left the value input
   45px wide ("metastati", "vemurafe"). It is an editor, not a reference
   table, so at <=560 each row is a card: field and source on line one,
   confidence and Remove beside them, the editable value full width below.
3. **Filter row hid two of four controls at 360.** The scroll-snap strip was
   928px inside a 328px sheet. At <=560 it is a 2x2 grid; the strip returns
   for tablets, where 707px shows two controls plus a partial third.
4. **Index statistics clipped at 1024 and 1280.** `214,883` and
   `v1.1-2026-12-06` were cut by 5-34px in a 124-152px fifth-of-a-strip cell.
   The strip sits in the results column, so it cannot afford five columns
   until 1536. It now uses 3 columns below that, and the version/date labels
   are 13px mono instead of 14px.
5. **The measured table asked for 128px too much scroll at 360.** 46rem ->
   38rem plus 12px type and wrapping source paths; the scroll region stays
   focusable and named.
6. **Seven interactive families were under the 24px target size**: result
   actions (13px), row-remove/criteria-toggle (13px), nav links (17px), the
   wordmark (18px), "How it works" (22px), the chip remove button (20px) and
   the registry link (20px). All are 24px now, with no added fill: the
   underline stays the visible mark. The two exceptions left are the 13px
   checkbox inside its own `<label>` (the label is the hit area) and inline
   links inside prose, both WCAG 2.5.8 exemptions.
7. **1920 was a 1152px column in a sea of canvas.** The sheet widens at 1536
   and 1920; the About reading measure and the dialog do not.

## Motion inventory

Four animations, all one-shot, all transform/opacity only (CLS stays 0). No
parallax, no loop, no scroll-triggered animation.

| Name | Element | Trigger | Timing | Purpose |
| --- | --- | --- | --- | --- |
| `hero-rise` | eyebrow, h1, lede, actions | first paint | 320ms `--ease-out`, 0/40/80/120ms stagger, 8px rise | Carries the eye from the eyebrow fact to the headline, lede and primary action in reading order; the page opens on a numerical claim and the stagger says which number to read first |
| `scrim-in` | `.modal-backdrop` | dialog open | 160ms `--ease-standard`, opacity | Separates the two layers before the sheet arrives; without it the page appears to blink into a new view |
| `sheet-in` | `.modal` | dialog open | 200ms `--ease-out`, opacity + 8px rise | Reads as a sheet arriving over a live page rather than a document swap; no scale, because shrinking the page behind a dialog is theatre |
| `skeleton-in` | `.skeleton-bar` | results loading | 320ms `--ease-out`, opacity 0.35 -> 1 | Acknowledges the placeholder once. It replaces the old `skeleton-pulse` infinite alternate, which was motion for its own sake and competed with the content that replaced it |

Hover and focus: 120ms `--duration-fast` colour/background/border transitions
on buttons, links, nav links, the wordmark, the secondary CTA, the theme
toggle, chips, export buttons and table row controls. Inputs transition
border-colour on focus. Nothing moves on hover; the design's feedback is
colour and rules, not translation.

Reduced motion: every entrance is authored inside
`@media (prefers-reduced-motion: no-preference)`, and `base.css` keeps a
belt-and-braces `@media (prefers-reduced-motion: reduce)` override
(`animation: none !important`, `animation-delay: 0ms`, transitions 0.01ms,
`scroll-behavior: auto`). Verified in Chrome with `Emulation.setEmulatedMedia`:
with reduce, `.hero__title` computes `animation-name: none`, delay `0s`,
opacity `1`; with no-preference it computes `hero-rise`, `0.32s`, `0.04s`.
Content is never hidden waiting for an animation, because no rule sets
`opacity: 0` outside the animation itself.

## Performance

Production build (`npm run build`, Vite 5.4.21, 69 modules):

| Artifact | Raw | Gzip |
| --- | --- | --- |
| `index.html` | 2.00 kB | 0.94 kB |
| `index-*.css` | 79.67 kB | 12.66 kB |
| `index-*.js` | 242.03 kB | 73.91 kB |
| `archivo-latin-wght-normal.woff2` | 34.93 kB | (woff2, already compressed) |
| `jetbrains-mono-latin-wght-normal.woff2` | 40.40 kB | (woff2, already compressed) |
| All 9 emitted font files | 167.02 kB | - |

Initial load for an English reader: **6 requests** (HTML, CSS, JS, two
preloaded fonts, favicon) and about **163 kB compressed** (12.66 + 73.91 +
0.94 + 75.33 + 0.54). The other seven font subsets stay unicode-range-gated
and were never requested; the browser's resource-timing log showed exactly
the two latin woff2 files.

What changed for delivery:

- Both variable fonts are preloaded in `index.html` with
  `rel="preload" as="font" type="font/woff2" crossorigin`. Vite rewrites the
  two `href`s to the hashed asset URLs, and they match the `url()` in the
  built CSS exactly, so the preload is not a duplicate download.
- `build.assetsInlineLimit: 0`: Vite was inlining the two smallest woff2
  subsets as base64 into the render-blocking stylesheet (79.38 kB raw /
  14.77 kB gzip). Moved out, the stylesheet is 12.66 kB gzip (-2.11 kB
  on the blocking request) and the unused subsets are separate files that
  nothing fetches.
- Render path: one render-blocking stylesheet (12.7 kB gzip), one deferred
  module (73.9 kB gzip), one inline theme script that must stay synchronous to
  avoid a flash of the wrong palette. No other blocking requests.
- CSS audit: a selector-usage scan over every product `.tsx` found one
  genuinely unreferenced utility (`.hairline-rule`, 262 B, kept as a
  documented base utility). Every other "unused" class is built by template
  (`status-badge--${tone}`, `verdict-panel--${tone}`, `arch-node--${muted}`),
  so there is no dead selector block worth deleting.

Local paint numbers (headless Chrome, unthrottled, `python3 -m http.server`
therefore **no compression on the wire**): FCP 316ms at 360 and 1920, in both
themes; CLS 0.00 at every size; DOMContentLoaded 158ms, load 161ms. These are
loopback numbers with no CPU or network throttling: useful as a floor and as
a CLS check, not as field data.

Not measurable here, and why:

- **No Lighthouse run.** Lighthouse is not installed in this WSL image and the
  brief rules out new dependencies; `npx lighthouse` would also download a
  package plus a second Chrome. So there is no Lighthouse performance score,
  no simulated-throttling trace and no per-audit opportunity list.
- **No LCP number.** The audit injects mock results after load, so the
  largest-contentful candidate is repeatedly replaced by data that a real
  server would have delivered with the first response; the 3.76s observed at
  1920 is an artifact of that injection, not a paint problem. FCP is stable
  and reported above.
- **No INP/TBT.** No interactions were scripted beyond focus, so there is no
  interaction-latency sample.
- **No real-network numbers.** Everything ran on loopback against the
  uncompressed build output; use the gzip column above for transfer estimates.

## Accessibility

- axe-core (the version pinned by `jest-axe`) run **in Chrome**, not jsdom, on
  all four routes at 360 and 1920, in dark and light: **16 runs, 0
  violations**. Because it ran in a browser, `color-contrast` was actually
  evaluated rather than returned as "incomplete"; the only incomplete entries
  are SVG `<text>` inside the two schematics, where axe cannot compute a
  background under the glyph (unchanged from T6; the token contrast test
  covers those colours).
- Three structural findings the jsdom suite could not see, all fixed:
  - the safety banner sat in a bare `<div class="container">` outside every
    landmark (`region`). It now lives at the top of `<main>`, which also makes
    it reachable with the skip link and hidden with the page when a trial
    sheet prints.
  - the filter rail was an `<aside>` inside `<main>`
    (`landmark-complementary-is-top-level`). It is a named `role="region"`
    now, and the one component test that queried `complementary` was updated.
  - the registry eligibility `<pre>` scrolls 24rem of text but could not take
    focus (`scrollable-region-focusable`). It is focusable and labelled.
- Keyboard at 360, per page: the first four stops are Skip to main content,
  the wordmark, Search, Match; on every page all 15-33 stops were on screen
  and every one had a non-zero focus ring. The trial sheet traps Tab inside
  the dialog, closes on Escape and restores focus to the trigger.
- `App.test.tsx` still asserts the safety banner's `note` role; moving it
  inside main does not change its role or text.

## Verification

- `npm run lint` -> clean.
- `npm test` -> 32 files, 240 tests passed (was 222 at T6; +18: the
  responsive/motion/delivery contract file, including the extracted-editor
  card rule).
- `npm run build` -> green (`tsc -b` + Vite), sizes above.
- Browser audit: 28 route x width measurements (search, match, about, detail
  at 360/390/768/1024/1280/1536/1920) -> 0 overflowing elements and 0 clipped
  text boxes; 16 axe runs -> 0 violations; 4 tab-order traces at 360 -> 0
  off-screen stops, 0 stops without a focus ring.
- Print: `Page.printToPDF` on the open trial sheet at 1024px produced 5 A4
  pages with the sheet's type and rules; the print block now pins
  `animation: none; opacity: 1; transform: none` on the sheet and scrim so a
  print taken during the 200ms entrance cannot capture them mid-flight.
- Motion: computed styles read back under both `prefers-reduced-motion`
  values; `hero-rise` is active only under `no-preference`.
- Unchanged and re-checked: no `infinite` animation remains anywhere in
  `index.css` or `App.css`; `styles/responsive.test.ts` fails if one is added.

# Design track T8: industrial editorial pass

- Date: 2026-12-11
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/src/styles/tokens.css`, `web/src/styles/base.css`,
  `web/src/index.css`, `web/src/App.css`, the three schematics plus two new
  ones, `MatchPage`, `TrialDetail`, their tests and stylesheet contracts.
  No API, Python, Rust, infra or benchmark changes. No new dependencies.

## What changed

This was a polish pass on the approved direction, not a restart. The black
canvas, Archivo display type, mono metadata, editorial result rows, dark
default and magenta stat band stay. The work concentrated on the technical
schematics, magenta discipline, and the Match page hierarchy.

### Shared drawing grammar

`tokens.css` now owns the schematic scale:

- `--schematic-stroke: 1px`
- `--schematic-stroke-accent: 2px`
- `--schematic-kicker-size: 0.625rem`
- `--schematic-label-size: 0.9375rem`
- `--schematic-note-size: 0.625rem`
- `--schematic-tracking: 0.09em`
- `--schematic-tracking-kicker: 0.14em`

The hero pipeline, Match eligibility flow, trial criteria parse and About
architecture now all read these tokens. Metadata labels are uppercase in
every drawing, while node and stage names stay in the display face. Accent
appears only as one marker or check per drawing, never as a fill.

`styles/designPass.test.ts` reads the shipped CSS and fails if a drawing
drops the shared token, if label casing drifts, if the stacked/wide swap is
removed, or if accent type returns to body links and section kickers.

### Hero pipeline (`PipelineDiagram.tsx`, `index.css`)

- The wide elevation now has leader lines from each measured figure to its
  stage and marks only `9,000 RECORDS` and `P50 4.1 MS` in accent type.
- The compact drawing carries the same two numbers on the right, plus
  `21.2 MB` and `INCLUSION + EXCLUSION`, and three right-rail flow arrows
  between stages. No number is hidden on phones any more.
- The wide drawing swaps in at 1280px, not 1024px. At 1024 the 1160-unit
  elevation was scaling its 10px labels to about 8px; the stacked drawing
  now holds that width at 32rem and stays legible. `layout.test.ts` was
  updated for the intended breakpoint change.
- The accessible descriptions now state the measured claim, not just the
  stage names.

### Match eligibility flow (`EligibilityFlow.tsx`, `MatchPage.tsx`)

New signature figure: `FIG. 02 / ELIGIBILITY FLOW`, placed at the top of the
results column, beside the profile form at desktop and above the verdict
legend everywhere.

- Wide variant: 600x300, drawn at the width of the desktop verdict column so
  it renders near 1:1 instead of being shrunk. Profile -> Criteria -> Check
  (Satisfied / Violated / Unknown) -> Verdict (Likely eligible / Possibly
  eligible / Likely ineligible).
- Compact variant: stacked 360x540 drawing below 1280.
- Unknown is a first-class branch. Every status has a word, a glyph and a
  border, so colour is never the only signal.
- The drawing is static SVG and adds no tab stops. It does not change the
  profile form, request body, result grouping or result cards.

### Trial criteria parse (`CriteriaSchematic.tsx`, `TrialDetail.tsx`)

New `FIG. 03 / CRITERIA PARSE` at the top of the eligibility section, before
the registry text, so the reader sees the path before the source:

- Registry text -> parsed criteria (count) -> two readings (inclusion /
  exclusion count) -> numbered rows.
- Counts come from the same `eligible_criteria` array that renders the list,
  so the drawing cannot claim a number the list does not carry.
- Wide at 1024px and up, stacked below it. Both use the shared schematic
  classes and the About architecture stroke and label scale.

### About architecture (`ArchitectureDiagram.tsx`, `App.css`)

- The full 960x540 elevation is unchanged in content.
- A compact 360x566 stacked drawing now replaces it below 1280px. It shows
  the seven request-path nodes and condenses the offline loop to one ruled
  note (`OFFLINE EVALUATION / BEIR -> HARNESS -> LUCENE, NOT SERVING`), rather
  than shrinking 10px labels to 4px.
- The compact drawing uses a separate arrowhead marker id, so both SVGs can
  live in the DOM without duplicate ids.
- Architecture sizes and strokes now use the shared schematic tokens.
- `ArchitectureDiagram.test.tsx`, `AboutPage.test.tsx` and
  `styles/aboutLayout.test.ts` were updated for the two-variant structure.

### Magenta discipline

Accent was removed from body-like text and section metadata:

- Global `a` is ink with an accent underline; accent type returns on hover.
- `.link-button` follows the same pattern.
- Section kickers moved from accent to the subtle ink ramp:
  `match-head__kicker`, `about-hero__kicker`, `stats-panel__kicker`,
  `extracted-panel__head .mono-label`, `match-hint--privacy .mono-label`.
- The active autocomplete option now keeps ink text on the soft accent tint.
- Accent is still spent on: the primary CTA and header pill, the stat band,
  key numbers (result count, rank, corpus size, parsed index, criterion id,
  match fieldset index, the winning loss card), focus rings, rule markers,
  the pipeline check and the small drawing markers.
- A source contract in `designPass.test.ts` asserts the link rule, the
  kicker colours, the focus ring, the CTA, the stat band and the schematic
  markers.

### Hierarchy and type

- Match page h1 moved from `--text-display-3` to `--text-display-2` with the
  black weight. It is now the page's display statement like the About hero,
  rather than a section heading.
- No copy or measured number changed. Hero and stat band still read 9,000
  studies, 4.1 ms p50, 0.67 nDCG@10 on SciFact against Lucene 0.68, and 96.4%
  parser negation accuracy. The pipeline fine print still reads 21.2 MB with
  positions (the splitter build in `docs/benchmarks/summary.md`). The
  615,411-study full-registry measurement is not referenced on the demo.

## What was left alone

- The hero copy, four stat values and the full-bleed accent band already
  matched the brief.
- Result cards, the search filter rail, the About measured table and the
  architecture elevation's node layout were already editorial and on-grammar.
- Palette, fonts, radii, motion rules and theme model were unchanged.
- The trial registry text and parsed criteria list keep every existing
  behaviour, mark, number and data contract.

## Verification

- `npm run lint` -> clean.
- `npm test` -> 35 files, 257 tests passed (was 32 files, 240 tests). New:
  `EligibilityFlow.test.tsx` (4), `CriteriaSchematic.test.tsx` (4),
  `styles/designPass.test.ts` (7), plus one compact-architecture test and one
  trial-parse drawing test. Existing assertions were updated only for the
  intended changes: the pipeline swap at 1280, architecture token stroke
  width, two architecture images on About, and the new figures on Match and
  TrialDetail.
- `npm run build` -> green (`tsc -b` + Vite 5.4.21, 71 modules). CSS 83.53 kB
  raw / 13.12 kB gzip; JS 258.54 kB raw / 77.23 kB gzip. Fonts unchanged.
- Browser audit (headless Chrome on Windows, CDP, production build served
  from a static server with fixture API responses):
  - 36 route x width x theme measurements (search, match, about at 360, 390,
    768, 1024, 1280, 1536, dark and light): 0 elements beyond the viewport,
    0 document scroll overflow, and every schematic swapped at its intended
    breakpoint.
  - 12 trial-sheet measurements (same widths and themes, opened from a
    fixture result): 0 overflow and the criteria drawing swapped at 1024.
  - 16 axe runs (search results, match, about, open trial sheet at 360 and
    1280, dark and light): 0 violations. The only colour-contrast
    incompletes were SVG `<text>` nodes, where axe cannot resolve a
    background under the glyph; the token contrast test covers their
    colours. The About measured table also returned a `th-has-data-cells`
    incomplete for its grouped row headers.
  - Keyboard trace at 360 on About: skip link, wordmark, Search, Match,
    About, theme toggle, header CTA, next link; every stop had a 2px
    `rgb(255, 45, 120)` focus ring. The new drawings add no tab stops.
  - Screens reviewed in dark and light at 360 and 1280: hero, wide and
    compact pipeline, match form with both flow variants, About with both
    architecture variants, search results, and the open trial sheet.
- Not re-verified: print output for the new Match and criteria figures; a
  live Rust API and real corpus (fixtures were used for browser data); Safari
  and Firefox rendering.

# Design track T9: clean URLs, restrained motion and SEO polish

- Date: 2026-12-12
- Repo: /root/projects/trialscope (WSL2 Ubuntu, audited from Windows headless
  Chrome 158)
- Scope: `web/index.html`, `web/src/App.tsx`, the router and URL-state
  modules, `Hero`, `SearchPage`/`SearchBar`, `ResultCard`, `SuggestInput`,
  `TrialDetail`, `AboutPage`, the four schematics, `lib/theme.ts`, and the
  stylesheets plus tests. Icons, `og-image.png`, `site.webmanifest`,
  `robots.txt` and `sitemap.xml` already existed and were referenced, not
  regenerated. No API, Python, Rust, infra or benchmark change; no new
  dependency and no commit.

## Clean URLs, with state kept in the fragment

Pages are now addressed by path: `/`, `/search`, `/match`, `/about`.

- `routeHref` returns `/`, `/match`, `/about`; `parseRoute(pathname, hash)`
  maps the pathname (trailing slash accepted, `/search` as a search alias)
  and only falls back to a legacy `#/match` hash on the root.
- Page state (query, filters, match profile) stays in the URL fragment:
  `/search#q=diabetes&status=RECRUITING`, `/match#p=...`. The fragment is
  never sent to CloudFront, S3 or the API logs; moving the state to a path
  query would have put search terms and a compact health profile into
  request logs, which the privacy rule forbids.
- `writeHashParams` now writes the clean path and `#params`; an empty state
  keeps the canonical path (`/`, `/match`, `/about`). `hashParams` accepts
  `#q=...` and still parses the old `#/search?q=...` shape.
- Legacy links migrate in place with `history.replaceState`
  (`#/match?p=...` -> `/match#p=...`, `#/search?q=...` -> `/search#q=...`),
  so there is no redirect loop and the back stack is not polluted.
- `useRoute` listens to `popstate` and the internal `trialscope:navigate`
  event; a `hashchange` that only edits state leaves the route and the page
  mounted. `navigate()` pushes a path and emits the event.
- `App` has one delegated click handler for same-origin `<a href="/...">`
  links without `target`, `download` or modifier keys. It calls
  `preventDefault` and `navigate`, so the header, Hero's `How it works`, the
  footer links and the sheet's "Return to results" all work without a page
  load while remaining real anchors. Re-clicking the current route only
  scrolls to the top and never drops the visible state fragment.

## Per-route metadata

`web/src/lib/meta.ts` holds the route table and pure `applyPageMeta`, plus a
`usePageMeta(route)` hook used once in `App`.

| Route | Title | Canonical |
| --- | --- | --- |
| `/` | `TrialScope - Search clinical trials` | `https://trialscope.noblechicken.me/` |
| `/match` | `Check trial eligibility - TrialScope` | `https://trialscope.noblechicken.me/match` |
| `/about` | `How TrialScope works - TrialScope` | `https://trialscope.noblechicken.me/about` |

Each route has a unique description (the search description is the static
one). The hook updates `document.title`, `meta[name=description]`,
`link[rel=canonical]`, `og:title`, `og:description`, `og:url`,
`twitter:title` and `twitter:description`, reusing existing tags and adding
missing ones. Canonical and `og:url` never include the fragment.

`web/index.html` carries the production head before React runs: 57-character
title, the exact description, canonical, `robots`, the full icon set, the
two OS-driven theme colours, Open Graph, Twitter `summary_large_image`, and
a schema.org `@graph` with `WebSite` and `SoftwareApplication` (no rating,
publisher or author claimed). The `<noscript>` sentence sits before the app
shell, not over it.

## Motion system

Rules: transform/opacity (and `stroke-dashoffset`) only, every new animation
or transition inside `prefers-reduced-motion: no-preference`, one-shot, no
scroll listener, no layout property animated.

- `web/src/lib/reveal.ts`: `IntersectionObserver` adds `is-inview` to
  `[data-reveal]`. The hidden state is armed by `html.reveal-ready`, added
  only when the observer exists, so a no-JS reader is never given opacity 0.
  Without `IntersectionObserver` (jsdom) everything is revealed at once.
  Plain editorial blocks already on screen are marked before the class is
  armed, so a route change never fades out visible content; schematics keep
  their one-shot entrance. `App` re-observes on route and trial-sheet
  changes, and `SearchPage`/`TrialDetail` re-observe when a response or the
  trial record mounts new revealed elements.
- Route change: `.route-frame` (keyed by route) runs a 180ms opacity/4px
  rise. Header and footer are outside it and do not animate.
- Results: `.results[data-animate='true']` staggers the first eight rows at
  22ms steps, 240ms each. `SearchPage` compares an nct_id signature and turns
  the animation off when a new response has the same result set. Hover or
  focus-within lifts a row 2px and strengthens its top hairline over 120ms.
- Hero: the existing `hero-rise` stays. A masked, low-contrast drafting grid
  (`.hero::before`) and four corner ticks (`.hero__inner::before`) sit behind
  the text without extending past the gutter (0px overflow at 360). The stat
  band's magenta rule sweeps in with a 320ms `scaleX`, and the pipeline
  connectors draw once over 900ms using `pathLength="1"`; SVG labels fade in
  at 900ms, after the stroke, not before.
- EligibilityFlow, CriteriaSchematic and ArchitectureDiagram use the same
  draw/fade reveal. Their `role="img"`, `<title>` and `<desc>` are unchanged.
- Micro-interactions: the active nav rule grows from the left with a 200ms
  transform, the CTA arrow nudges 2px, buttons press 1px, chips/sort/filter
  controls transition colours over 120ms, and `<details>` summaries rotate a
  caret. `aria-current="page"` still marks the active page; the underline now
  makes it unmistakable.

## Intuitiveness

- `/` focuses `#trial-search` from anywhere outside an input, textarea,
  select or contenteditable; a `kbd` hint appears beside the field from
  768px up. Escape behaviour is unchanged (it closes the suggestion list and
  keeps typed text).
- The initial search state now has a compact three-step strip (01 search
  the registry, 02 read the ranked studies, 03 check eligibility) with text
  links to `/about` and `/match`. It is ruled editorial text, not a card, and
  makes no data call.
- The result count already had a polite live region in `ResultsHeader`; it
  is unchanged.
- The suggest combobox now opens only while focused (`aria-expanded` follows
  focus) and declares `aria-owns` while open. Axe flagged the old
  `aria-expanded="true"` with no owned listbox when a restored query opened
  the popup before focus; the browser audit now reports 0 violations.

## Icons and browser chrome

`index.html` references the existing set without touching its bytes:
`favicon.ico` (32), `favicon.svg`, `favicon-32.png`, `favicon-16.png`,
`apple-touch-icon.png` (180), `safari-pinned-tab.svg` (`#ff2d78`),
`site.webmanifest`. Two `theme-color` tags cover dark `#0a0a0c` and light
`#f4f1e9` for a no-JS first visit; once the theme resolves,
`applyThemeColor` keeps one active tag (no media query) and `ThemeToggle`
updates it, so mobile browser chrome matches the chosen palette.

### Files touched

- `web/index.html`
- `web/src/App.tsx`, `web/src/App.test.tsx`
- `web/src/lib/router.ts`, `router.test.ts`, `router.test.tsx`
- `web/src/lib/urlstate.ts`, `urlstate.test.ts`
- `web/src/lib/meta.ts`, `meta.test.ts`
- `web/src/lib/reveal.ts`, `reveal.test.tsx`
- `web/src/lib/seo.test.ts`, `web/src/lib/theme.ts`
- `web/src/components/Hero.tsx`, `Hero.test.tsx`, `PipelineDiagram.tsx`
- `web/src/components/SearchPage.tsx`, `SearchPage.test.tsx`, `SearchBar.tsx`
- `web/src/components/ResultCard.tsx`, `SuggestInput.tsx`
- `web/src/components/TrialDetail.tsx`, `TrialDetailRedesign.test.tsx`
- `web/src/components/AboutPage.tsx`, `ArchitectureDiagram.tsx`
- `web/src/components/EligibilityFlow.tsx`, `CriteriaSchematic.tsx`
- `web/src/App.css`, `web/src/styles/responsive.test.ts`,
  `web/src/styles/motionPass.test.ts`, `web/src/test/setup.ts`
- `docs/logs/DESIGN.md`, `docs/logs/SEO.md`

## Verification

- `npm run lint` -> clean.
- `npm test` -> 39 files, 292 tests passed (was 35 files, 257 tests). New
  files: `lib/meta.test.ts` (6), `lib/reveal.test.tsx` (3),
  `lib/seo.test.ts` (5), `styles/motionPass.test.ts` (4); router, urlstate,
  App and SearchPage gained the clean-URL, legacy, interception, metadata,
  theme-colour and `/` tests.
- `npm run build` -> green (`tsc -b` + Vite 5.4.21, 73 modules). CSS 89.37 kB
  raw / 14.28 kB gzip; JS 266.67 kB raw / 79.67 kB gzip; `dist/index.html`
  6.17 kB raw / 1.94 kB gzip. Fonts unchanged.
- Intended assertion updates: Hero's About href `#/about` -> `/about`;
  TrialDetail's "Return to results" `#/search` -> `/`; SearchPage copy-link
  `#/search?q=` -> `/search#q=` (and no `?q=`); the animation-name list in
  `responsive.test.ts` grew by the five new one-shot keyframes; the test
  setup resets the URL to `/` instead of the current pathname.
- Production build served from a local static server with fixture API
  responses (same origin, port 8080), headless Chrome over CDP:
  - Direct loads `/`, `/search`, `/match`, `/about` all 200; `/search` and
    `/match` were requested as paths with no query or fragment.
  - 12 route x width x theme measurements (search, match, about at 360 and
    1280, dark and light): 0 elements past the viewport, 0 hidden revealed
    blocks after a scroll pass, correct `<h1>`, nav labels, `aria-current`
    and clean hrefs.
  - 12 axe runs on those routes: 0 violations. Incomplete results were only
    the pre-existing `color-contrast` on SVG `<text>` and the About measured
    table's `th-has-data-cells`. Extra runs with search results, match
    results and the open trial sheet: 0 violations.
  - `prefers-reduced-motion: reduce` at 360/1280 on all three routes:
    `document.getAnimations()` empty, `.route-frame` animation name `none`,
    no transform on the stat rule, `stroke-dashoffset: 0`, 0 hidden revealed
    elements. The same check with search results: card animation `none`,
    opacity 1.
  - Motion in the normal mode runs once and settles: result cards report
    `result-enter` with opacity 1; the route frame reports `route-enter`; the
    active nav underline and CTA arrow are present; the trial sheet's
    criteria figure reports `is-inview` with 0 visible SVG labels below
    opacity 1.
  - Keyboard: `/` from the page body focused `trial-search`; clicking a nav
    link changed the path and title with no reload, and Back restored the
    search path, fragment, title and result cards.
  - Legacy link `/#/match?p=...` migrated to `/match#p=...` with age 45
    restored; `/#/search?q=diabetes&status=RECRUITING` migrated to
    `/search#q=...` with input and filter restored, no redirect loop.
  - The fixture log recorded only `GET /`, `/search`, `/match`, `/about` (no
    `?`, `#`, `q=` or `p=`) plus the API calls; match POSTs log body length
    only. No page-state text reached the static server.
  - Assets: `/favicon.ico` (image/x-icon), the four PNG favicons/PWA icons
    (image/png), `og-image.png` (image/png, 101,213 B), `favicon.svg` and
    `safari-pinned-tab.svg` (image/svg+xml), `site.webmanifest`
    (application/manifest+json), `robots.txt` (text/plain),
    `sitemap.xml` (application/xml) all returned 200 with the expected type.
  - Console: no errors on `/`, `/search`, `/match`, `/about`.
- Not re-verified: a live CloudFront deployment (no deploy in scope; the
  fallback is the checked-in Terraform path in `docs/logs/SEO.md`), social
  card unfurls from the public crawlers, print output, and Safari/Firefox
  rendering. The browser data came from fixtures, not the Rust API.

# Design track T10: trial brief cards, compact table and the verdict fit

- Date: 2026-12-12
- Repo: /root/projects/trialscope (WSL2 Ubuntu; browser audit from Windows
  headless Chrome driven over CDP by Node 26)
- Scope: `web/**` and this log only. No Rust, Python, infra, API document,
  README or version file change; no new dependency and no commit. The API
  contract for `brief` was implemented client-side against the agreed shape
  and verified with a same-origin fixture, because the Rust stream that emits
  the field is running in parallel.

## What changed

### Result cards (`ResultCard.tsx`)

- A result with a `brief` now opens with the status badge, phase tag and
  study-type tag; the title; one template sentence; a four-column fact strip
  (Started, Completed or Last update, Enrollment, Location); condition and
  intervention chips (3 + 2 before `+N more`, cap 12); a `Why it matched`
  rule with the server snippet and the matched-field labels; an eligibility
  preview (criteria parsed, low confidence, age, sex); and the actions
  `View trial brief`, `Ranking detail` and `ClinicalTrials.gov ↗`.
- The score and the BM25 table moved behind `Ranking detail`, collapsed by
  default. The main row never shows a raw score.
- A result without a `brief` keeps the earlier title/meta/snippet layout,
  including the score, so older servers and existing fixtures still render a
  complete entry. The primary action keeps the name `View trial brief`
  because the trial sheet supplies the brief from the record.
- The title is highlighted from the raw query through React nodes. Query
  terms are escaped, deduplicated and matched case-insensitively; no
  `dangerouslySetInnerHTML`, and one-character terms and `field:value`
  filters are ignored. Mark styling follows the snippet accent rule rather
  than the browser's yellow.

### Compact results (`CompactResults.tsx`, `SearchPage.tsx`)

- A `Brief | Compact` switch sits between the stat strip and the export row,
  in a labelled `role="group"` with two `aria-pressed` buttons. The choice is
  saved under `trialscope-result-view` with guarded `getItem`/`setItem`, and
  defaults to `brief`.
- `CompactResults` is one `<table>` with a caption, eight columns (Rank,
  Trial, Status, Phase, Start, Enrollment, Conditions, Criteria) and a title
  button per row. It is wrapped in a labelled `role="region"` with
  `tabIndex={0}`; the region itself scrolls horizontally, so a phone gets a
  sideways table instead of a page-wide one.
- Filters, URL state, export controls and the sort control are untouched.

### Trial sheet (`TrialDetail.tsx`)

- The left column is now `At a glance`: template sentence, condition and
  intervention chips, and the fields the record carries (status, phase,
  study type, enrollment, start, completion, age, sex, healthy volunteers,
  countries, last update, registry snapshot). Study type, dates, enrollment,
  age, sex and healthy volunteers use the shared brief formatters.
- The right column follows the requested order: What is being studied
  (conditions, interventions, arm count), Who can join (age, sex, healthy
  volunteers, parsed-criteria counts and the existing eligibility schematic
  with the raw registry text and numbered spans), What is measured (primary
  then secondary outcomes, measure, time frame, short description or a
  disclosure for long text), Where and when, Registry summary, Full registry
  description (collapsed `<details>`, text kept in the DOM), Interventions
  and arms, then the unchanged registry link and safety wording.
- Loading, error, focus trap, Escape and the restore-focus path are
  unchanged. Empty rows are still omitted rather than printed as `Not
  reported`; a minimal record renders At a glance (NCT ID), the Who can join
  facts, and the registry summary, with no empty sections.

### Match cards (`MatchResultCard.tsx`)

- A briefed match entry adds the template sentence, the same fact strip and
  condition chips. The meta row shows three counts: Satisfied (derived from
  the parsed explanation lines), Violated and Unknown (the server counts).
  The criteria disclosure, source text, reason lines, verdict wording and
  safety language are unchanged. Without a brief the card is the earlier
  two-count layout.

### Eligibility flow (`EligibilityFlow.tsx`)

- The wide drawing stays on a 600-unit canvas so its 10px mono labels keep
  their near-1:1 size at 1280. The Check node narrows from 150 to 135 units
  and the Verdict node moves from x=480/w=110 to x=455/w=135, with its
  labels at x=463. The longest label now ends inside the accent box with
  room to spare; no word is clipped. The narrow drawing at 360 was already
  wide enough and is unchanged.

## Data contract

```ts
interface ResultBrief {
  status: string | null
  phase: string | null
  study_type: string | null
  start_date: string | null
  completion_date: string | null
  last_update_date: string | null
  enrollment: number | null
  countries: string[]
  conditions: string[]
  interventions: Array<{ name: string; type: string | null }>
  summary: string | null
  criteria: { inclusion: number; exclusion: number; low_confidence: number }
  age_min_days: number | null
  age_max_days: number | null
  sex: string | null
  healthy_volunteers: boolean | null
  primary_outcomes: string[]
}
```

- `brief?: ResultBrief | null` is additive on `SearchResult` and
  `MatchEntry`; every existing field is unchanged.
- `TrialRecord` gains optional `start_date`, `completion_date`, `outcomes`,
  `arms` and `brief` so the sheet can read the record the server already
  stores. `briefFromRecord` builds the same shape from the record when the
  endpoint does not send a brief; criteria below `0.75` confidence count as
  low confidence.
- Display rules: ISO dates at `month` or `day` precision (`2019`,
  `Aug 2019`, `26 Aug 2019`), missing values `Not reported`, malformed
  values returned raw; enrollment grouped `1,234` without `Intl`; study type
  and sex normalized; age `18+`, `18–65`, `Up to 65`; one country or
  `N countries`.
- `briefSentence` is a template, not a generator: status + phase + study
  type + up to two conditions, then enrollment, start/completion and
  country count. It never says planned or actual enrollment. Conditions over
  the length budget fall back to one, then none, before any hard cut.
- `highlightText` returns React nodes (`createElement('mark')`); the
  registry text and the reader's query are always escaped.
- `matchedFields` maps `brief_title`/`title` to `title`, keeps known fields
  and turns other fields into words (`mesh_terms` -> `mesh terms`), joined
  with `and`.
- `outcomeItems` returns primary rows first, then secondary, and skips other
  kinds or empty rows.

## Responsive rules

- 360: fact strip 2x2; chips wrap; the compact region is 328px wide around
  a 744px table, and the document stays 360/360. The trial sheet stacks.
- 768: fact strip four columns; trial facts two columns.
- 1024: trial sheet returns to the specification/content columns; match
  layout unchanged.
- 1280: the compact table fits its 760px column (760/760) with no sideways
  scroll; the eligibility wide drawing is shown at 10px labels.
- 1536 and 1920: container widths unchanged.
- Magenta remains reserved for the primary CTAs, the selected view rule,
  ranks/key markers, focus and the existing snippet/title highlight. No new
  colour token or dependency.

## Accessibility

- The view switch is a labelled group of real buttons with `aria-pressed`;
  it is keyboard operable and remembers its choice.
- The compact table is a named table inside a named, focusable scroll
  region. Arrow keys scroll it at 360 (measured 40px after one ArrowRight)
  and the page itself never scrolls sideways.
- Result titles remain the heading and the accessible name of each article;
  the rank keeps its visually hidden label; status keeps text plus glyph.
- Chips are lists; the external trial link names its new-tab behaviour and
  uses `rel="noreferrer noopener"`.
- The trial sheet keeps one `h2`, ordered `h3` sections and `h4` groups; the
  raw eligibility text and source spans are untouched, and disclosures keep
  their text in the DOM.
- The EligibilityFlow remains two labelled `role="img"` drawings with
  `title`/`desc`; all three verdict labels are inside the drawing at 1280
  and 360.

## Verification

- `npm run lint` -> clean (ESLint 9.39.5, `--max-warnings=0` also clean).
- `npm test` -> 42 files, 347 tests passed (was 39 files, 292 tests). New
  files: `lib/brief.test.ts` (28), `components/CompactResults.test.tsx` (5),
  `styles/briefLayout.test.ts` (5); additions to ResultCard (+6), SearchPage
  (+3), TrialDetailRedesign (+5), MatchResultCard (+2), EligibilityFlow (+1).
- `npm run build` -> green (`tsc -b` + Vite 5.4.21, 76 modules). CSS 99.23 kB
  raw / 15.41 kB gzip; JS 284.57 kB raw / 84.35 kB gzip. Fonts unchanged.
- Production build served from a Windows Node static server on
  `localhost:8080` with a same-origin fixture API that sends `brief` on two
  of three search hits and on match entries, plus one legacy hit without it.
  The trial endpoint returned one rich, one moderate and one minimal record.
  This is the fixture the Rust stream will replace; the live API was not
  queried during this pass.
- 35 measured scenarios plus a four-check follow-up:
  - 20 axe runs across `/`, `/search` (brief and compact) and `/match` at 360
    and 1280 in dark and light, plus the trial sheet at 360 and 1280 in both
    themes: 0 violations. The 168 `color-contrast` incompletes are the
    pre-existing SVG-text cases and aria-hidden glyphs/arrows, not failed
    text blocks.
  - 0 elements past the viewport outside `.compact-results`; document width
    equalled the viewport at every measured page and width.
  - Compact region: 328/744 at 360 (scrolls) and 760/760 at 1280 (fits);
    keyboard ArrowRight moved it 40px. No page-level overflow.
  - Trial sheet: 1135/1135 at 1280 and 360/360 at 360; no element crossed the
    dialog edge.
  - Eligibility: at 1280 the wide drawing is `display: block` on
    `0 0 600 300`; all three verdict labels are inside the SVG (right edge
    1151 of 1171) at 10px. At 360 the narrow drawing is shown and all three
    labels are inside (right edge 176 of 344) at 10px.
  - Result cards: 3 cards = 2 brief + 1 legacy fallback at both widths and
    themes; chips showed `+2 more` in each list; the preview read
    `24 criteria parsed`, `3 low confidence`, `18+`, `All sexes`.
  - Match cards: Satisfied 1 / Violated 0 / Unknown 1 at both widths and
    themes, with the recent brief sentence and four facts.
  - Keyboard order at 1280: skip -> wordmark -> nav -> theme -> hero CTAs ->
    search field/button -> filters -> disclosures -> copy link -> sort ->
    Brief -> Compact; no trap or unexpected control.
  - Screenshots (local temp, not committed): search brief/compact at 360 and
    1280 in dark and light, the legacy card, rich and minimal trial sheets,
    match cards, and the eligibility drawing at both widths.
- Not verified: the real Rust API responses (the fixture carries `brief`),
  print output with the new disclosures, Safari/Firefox rendering, and a live
  deployment (no deploy in scope).

## Intended assertion updates

- `ResultCard.test.tsx`, `SearchPageRedesign.test.tsx`, `App.test.tsx`:
  `Why this result` -> `Ranking detail`/`Hide ranking detail`;
  `View trial details` -> `View trial brief`.
- `TrialDetailRedesign.test.tsx`: region `Specification` -> `At a glance`;
  study type `Interventional`; start `14 Dec 2018`; completion
  `31 Dec 2024`; age `18+`; sex `All sexes`; last update `1 Oct 2026`;
  snapshot `1 Nov 2026`; the minimal-record omission list gains Start,
  Completion and Healthy volunteers.
- `TrialDetail.test.tsx`: age `18 years and older` -> `18+`; Belgium is
  scoped with `getAllByText` because the country now also appears in the
  Where and when chips.
- `MatchPage.test.tsx`, `MatchPageRedesign.test.tsx`: the word `Satisfied`
  is scoped to the evaluated-criteria list, because the card now also shows
  a Satisfied count.
- `test/helpers.ts`: search result and match entries carry `brief`; the trial
  record carries start, completion, outcomes, an arm and healthy volunteers.
- `lib/format.ts`: `formatPhase` lost its redundant second replacement,
  which inserted a second space in `Phase  2`. Testing Library's whitespace
  normalizer had hidden the text defect; the brief sentence made it visible.

## What was left alone

- No change to the search or match request shapes, the safety wording, the
  verdict wording, the raw eligibility text, the source-span logic, the
  export path, URL state, the filter rail, motion hooks or the breakpoint
  ladder.
- The `brief` field is optional everywhere, so an older server continues to
  render the earlier cards and the trial sheet derives its brief locally.

## Post-review integration (2026-12-12)

The worker's pass was reviewed against the real API and tightened before
release:

- The API `brief` (search and match) was deployed first and contract-checked
  live: all 17 fields, real dates, criteria counts and summary cap. The web
  build uses those values and falls back to the local record derivation when
  the field is absent.
- **Low-confidence alignment.** The trial sheet had counted criteria below
  `0.75` while the API counts below `0.5`, so the same trial could show
  different counts on the card and in the sheet. `LOW_CONFIDENCE_BELOW` is now
  `0.5`, with a regression test covering the boundary.
- **Matched-field labels.** "Matched in title, official title, summary,
  description, conditions, interventions, eligibility text and mesh
  conditions" was replaced by the top three fields by summed contribution,
  translated to plain language (`title`, `summary`, `eligibility text`,
  `MeSH conditions`). The full table stays behind `Ranking detail`.
- **Compact table.** Conditions moved under the trial title (removing the
  cramped separate column), `NA` renders as `N/A`, and a phone-only
  "scroll sideways" hint explains the horizontal region. At 1280 the table
  fits the 760px results column; at 390 it scrolls inside a 348px region
  without page overflow.
- **Match cards open the trial sheet.** `onOpenTrial` is threaded from `App`
  through `MatchPage` and `MatchGroup`; match cards now show status, phase and
  study type flags, the fact strip, and a `View trial brief` action beside
  `Show criteria`.
- The eligibility verdict box was widened inside the original 600-unit
  canvas; the live labels are fully visible at 1280 and 360.

Verification after integration: **350 web tests**, lint and production build
green; live API contract check on search and match; live CDP checks of the
brief cards, compact table, trial sheet and match results at 1280 and 390;
`0` horizontal document overflow; CI run `49000089562` success on commit
`23f4f8f`; deployed assets `index-BbGnmrnP.js` / `index-Be99zIDR.css`,
CloudFront invalidation `IAJ2HKBHLYPWA3I02IOITZLB0E`. The match-card
`View trial brief` action was also exercised live: the dialog opens on the
matching record.

## T11 reference layer (2026-12-12)

**Principle.** The sheet already carries the criterion text; the reader still
has to know what "chronic kidney injury" or "steroids" mean. T11 attaches a
small, cited reference to the words that need it and leaves every other word
plain. It is a reading aid, not concept extraction and not medical advice.

### Files

- `web/src/lib/reference.ts` (new): `findReferenceTerms`,
  `referenceTermsInTexts`, `referenceHref`.
- `web/src/components/TermText.tsx` (new): inline term buttons that preserve
  the exact text and offsets.
- `web/src/components/ReferencePanel.tsx` (new): non-modal definition panel.
- `web/src/lib/reference.test.ts`, `TermText.test.tsx`,
  `ReferencePanel.test.tsx`, `styles/referenceLayer.test.ts` (new).
- `web/src/components/TrialDetail.tsx`: selected-term state, key terms, panel,
  parsed-criteria hint, registry 403 note.
- `web/src/components/CriteriaSchematic.tsx`: four `.criteria-stage` groups in
  each of the wide and narrow variants.
- `web/src/App.css`: `.term-link`, `.term-chip`,
  `.trial-reference-terms`, `.reference-panel`, `.trial-registry__note`, the
  FIG. 03 stage hover, and the T11 motion block.
- `TrialDetail.test.tsx`, `TrialDetailRedesign.test.tsx`,
  `CriteriaSchematic.test.tsx`: assertions updated (below).

### Interaction rationale

- **Inline term.** A recognized alias becomes a native button inside the
  parsed row: dotted ink underline, 30px hit area from an out-of-flow
  pseudo-element (no line-box shift), accent only on hover/focus. Matching is
  case-insensitive on a whole-word boundary; a letter, digit or hyphen
  touching the candidate means it is part of a larger word, so `cancerous`
  and `non-cancer` stay plain. Leftmost wins, the longest alias wins at one
  start (`type 2 diabetes`, `HbA1c`), and spans never overlap. Every
  unaffected character stays a text node: no HTML from the record.
- **Panel.** Non-modal labelled region, not a nested dialog: the sheet is
  already `aria-modal`, and a second dialog would create a second focus
  scope. The heading takes focus on open and on every related swap; Escape is
  stopped at the panel so one press closes the reference, not the sheet. The
  close button and Escape return focus to the exact button that opened the
  panel. `aria-live` is omitted on purpose: focusing the heading already
  announces the content once, and a live region would repeat it.
- **Related web.** Related terms are buttons that swap the panel in place;
  unknown ids are skipped, so a stale id can never render a broken link.
- **Key terms.** A compact chip row under the trial brief, only when the
  conditions or intervention names contain a curated term. It is a shortcut
  to the same panel, not a second vocabulary.
- **FIG. 03.** Each stage group lifts 3.5% on hover with a stronger box
  stroke, a brighter kicker/note and a bolder name. The groups are not
  focusable and the drawing stays one `role="img"`: the drawing is an
  enhancement, and the numbered list remains the accessible source. The
  same 3.5% keeps the first/last stages inside the 960- and 360-unit
  viewBoxes.
- **Registry note.** A 12px line under the link: wait and retry on a 403, and
  use the NCT id if it stays blocked. It is not a warning box and does not
  come before the action.

### Panel positioning

The panel is `position: fixed` **inside** the trial dialog, so it remains in
the `aria-modal` subtree; a portal to the backdrop would place it outside the
dialog and hide it from assistive technology. A fixed descendant is clipped
only when an ancestor establishes a containing block. The dialog's entrance
animation originally used `animation-fill-mode: both`, which left an identity
`transform: matrix(1,0,0,1,0,0)` on `.modal` forever and made the dialog the
containing block: the panel was offset by the dialog's top and the phone
bottom sheet would have sat at the end of a 4,866px sheet. The fill mode is
now `backwards` (the pre-animation state still applies; the post-animation
state is the element's own `transform: none`), so the panel is viewport-fixed
and escapes the dialog's scroll box. Live proof: `.modal` transform `none`,
panel `offsetParent` `null`, panel stays at `top: 160` while `.modal` scrolls
from 1460 to 420, and `elementFromPoint` at the panel corner returns the
panel. If a future change leaves a transform on `.modal` while the panel is
open, the panel must move to a wrapper outside the scroller.

### Sources and safety

No generated definitions and no new source URLs. The panel reads the curated
`web/src/data/reference.ts` vocabulary (21 terms, URLs checked 2026-12-12)
and links out; its source line is a real external link
(`target="_blank"`, `rel="noreferrer noopener"`). Every panel shows
"General reference, not medical advice. The study team decides how a
criterion applies." Raw eligibility text, source spans, parser confidence,
verdict wording and the safety sentence are unchanged. The 403 text follows
the observed 2026-12-12 behaviour recorded in the research note: the API and
static study page answered 200, so a 403 is an edge/rate-limit response, not
a missing trial.

### Verification

- `npm run lint`: clean.
- `npm test`: **46 files, 389 tests, all passing** (baseline 350 + 39).
- `VITE_API_BASE= npm run build`: green; `index-Db6ACpmA.js`,
  `index-DCmEkjn4.css`.
- Live production build behind a local fixture API:
  `/search#q=diabetes` -> first trial -> dotted `type 2 diabetes` opens the
  panel on Diabetes; source `https://medlineplus.gov/diabetes.html`, related
  "Medicines that affect glucose control" and "HbA1c", `/search#q=Diabetes`.
  Related swap moved focus to the HbA1c heading; Escape closed only the panel
  and returned focus to the `term-link`. Key-term chip opened the same panel.
  A 403 note is visible under `View on ClinicalTrials.gov` (12px, link keeps
  its 24px line above it).
- Geometry: 1280 panel 352px wide at `left 848 / right 1200` (sheet right
  edge 1216), `top 160`; 360 bottom sheet `0..360`, `bottom 800` of an 800px
  viewport, internal `overflow-y: auto`. Document horizontal overflow `0` at
  360 and 1280, dark and light. Panel `scrollWidth == clientWidth`.
- axe 4.10.2 in the live browser on `.modal` with the panel open: **0
  violations** in light and dark (whole-body run also 0). The 19
  `color-contrast` incompletes are the pre-existing SVG labels plus
  fixed-overlay backgrounds axe cannot resolve; they were present before
  T11's markup and are not violations.
- FIG. 03 hover at 1280: stage 1 and stage 4 computed
  `matrix(1.035, 0, 0, 1.035, 0, 0)` and their painted boxes stayed inside
  the SVG box (last stage right 1151 of 1164). Narrow last stage at 360 also
  stayed inside (right 312 of 329).
- Reduced motion via CDP emulation: `matchMedia('(prefers-reduced-motion:
  reduce)')` true and the same hovered stage computed `transform: none`.
- Screenshots (local temp, not committed): panel at 1280 dark/light, panel at
  360 dark/light, FIG. 03 hover at 1280, narrow drawing at 360, registry
  footer.

### Intended assertion updates

- `TrialDetail.test.tsx`: the parsed row's `getByText('breast cancer')`
  became a button lookup, because the word `cancer` is now a term button
  inside the same paragraph.
- `TrialDetailRedesign.test.tsx`: the axe case now opens the Cancer panel
  before running axe; four reference-layer cases cover open/close, related
  swap, Escape scope, key terms and the 403 note.
- `CriteriaSchematic.test.tsx`: every stage is one `.criteria-stage` group
  with one node box, one kicker and one name, and no focusable child.

### Left alone

- `EligibilityFlow.tsx` is unchanged. Its stages are 6 to 8 units apart and
  the check stage is three ruled rows, not one box; scaling those groups
  would overlap connectors and require redrawing the narrow variant. The
  brief allowed leaving it when the wrap was not clean.
- No definitions, source names, source URLs, aliases or related ids were
  edited. No backend, query, filter, export, routing or dependency changes.
- The registry link, safety sentence and loading/error states keep their
  wording and placement.

### Follow-ups

- `web/src/data/reference.ts` is currently ignored by the repo's `.gitignore`
  rule `data/` (line 2) and is not tracked. The feature imports it, so it
  must be force-added or moved to a tracked path before this change ships;
  that is an integration step outside the T11 file scope.
- The live run used a local fixture API, not the real registry-backed server.
  The real ClinicalTrials.gov outbound link was not fetched from the sheet in
  this pass (the 403 rationale is the one recorded in the research note).
- Safari/Firefox were not exercised; the fixed-inside-dialog behaviour relies
  on the standard containing-block rule and the `backwards` fill mode.

## T12 mobile filter rail disclosure (2026-12-13)

**Principle.** On a phone the filter form is a refinement tool, not the page's
opening argument. Below 1024px the rail now folds to one hairline strip, so the
first result follows the query after a short scroll instead of after status,
phase, country, age, sex, explanatory copy, advanced options and Copy link.
The desktop rail is untouched: same column, same sticky behaviour, same
controls, no toggle.

### Files

- `web/src/components/SearchPage.tsx`: `filtersOpen` state and its
  `matchMedia('(min-width: 1024px)')` initial value; the count of active
  filters and advanced switches; the disclosure button and the
  `#filter-rail-body` wrapper; the fold on a text search.
- `web/src/index.css`: `.filter-rail__toggle`, its label/readout/chevron,
  `.filter-rail__body`, the `data-open` rules, the collapsed hairline, the
  visually hidden legend below 1024px, and the desktop reset. The brief named
  `web/src/App.css`, but the search page and filter rail styles live in
  `index.css` (`App.css` begins at `.results-column`), so the new rules sit
  beside `.filter-rail`.
- `web/src/components/SearchPage.test.tsx`: one additive desktop-default test.
- `web/src/components/FilterRail.test.tsx` (new): five phone/tablet
  behaviour tests and the stylesheet contract.
- `docs/logs/DESIGN.md`: this section.

### Behaviour

- **Toggle.** A real `<button type="button" class="filter-rail__toggle">`
  before the body with `aria-expanded={filtersOpen}`,
  `aria-controls="filter-rail-body"`, a visible mono label `Filters`, the
  active count (`No filters active` or `N active`) and an 8px CSS chevron
  (1px borders, rotate 45deg closed / 225deg open, 120ms; the global
  reduced-motion switch removes the transition). The row is 40px tall, above
  the 24px target. It is hidden with `display: none` at 1024px and up.
- **Body.** The existing `Filters`, `AdvancedOptions`, the rerank warning and
  `CopyLinkButton` are wrapped in `<div id="filter-rail-body"
  class="filter-rail__body">`. Nothing is conditionally rendered: the body is
  mounted in every state, so the desktop rail, every existing test lookup and
  the hash-restore path keep finding the same controls.
- **Collapse.** Below 1024px `.filter-rail__body` is `display: none` unless
  the rail carries `data-open="true"`; the collapsed rail adds a bottom
  hairline and 8px bottom padding, making one ruled strip rather than a card.
  At 1024px and up the toggle is hidden and
  `.filter-rail[data-open] .filter-rail__body` is `display: contents`, so the
  rail's own grid and `gap: var(--space-4)` place the four children exactly as
  they did before the wrapper existed. The `[data-open]` attribute selector is
  needed for specificity: the plain `.filter-rail__body` rule would lose to
  the `[data-open='true']` grid rule.
- **Initial state.** `filtersOpen` starts true when `window.matchMedia` is
  unavailable (jsdom, non-browser) or `(min-width: 1024px)` matches; otherwise
  false. No resize listener: CSS re-expands the rail on the desktop side
  regardless of the attribute, so a resize cannot hide the desktop rail.
- **Count.** The strip reports `activeFilters(filters).length` plus one each
  for `rerank` and `expand`, i.e. the rail's own controls. `k` and `sort` are
  not counted: `k` has no control on this page and sort belongs to the results
  header, so counting them would make "N active" disagree with everything
  visible in the rail.
- **Search submit.** The `SearchBar` callback (Enter or the 400ms debounced
  live search) folds the rail when the trimmed query is non-empty. The fold is
  optimistic on submission rather than after the response, so the skeleton and
  then the results are the first thing visible; an error renders in the
  results column that is now on screen. Filter, advanced, clear, sort, view and
  export changes never fold the rail.
- **Legend.** Below 1024px the fieldset legend is visually hidden because the
  toggle already prints `Filters` two lines above it; it stays in the
  accessibility tree through the clip technique used by `.visually-hidden`.
- **Focus.** The toggle precedes the body in DOM order and `aria-expanded`
  mirrors the CSS state. The only fold triggers are the toggle itself and the
  search bar, both outside the body, so collapsing never removes the focused
  element. Enter and Space are native `<button>` activation; no focus trap, no
  roving tabindex.

### Measurements

Production build (`VITE_API_BASE=`) served from a local fixture
`/api/v1/search|stats` on `127.0.0.1:4180`; headless Chrome 158.0.8127.109
over CDP:

- **360x800**, `/search#q=diabetes`, three results:
  - collapsed: rail 66px tall; the results column starts 98px below the rail
    (66px strip + the existing 32px layout gap) and the first result card sits
    477px higher on the page than when the rail is open (page top 2281 vs
    2758). With the rail scrolled to y=120 (clear of the sticky header) the
    first card starts at y=461 of 800, inside the viewport.
  - open: rail 544px tall; results column at y=696 and the first card at
    y=938, below the 800px fold.
  - the strip reads `FILTERS No filters active`; status + phase give
    `FILTERS 2 active`; after Clear filters a country change gives
    `FILTERS 1 active` and the rail stays open; submitting
    `diabetes type 2` folds it to `aria-expanded="false"` and the strip
    returns to 66px.
  - document horizontal overflow `scrollWidth - clientWidth = 0`.
- **1280x900**: toggle `display: none`; body `display: contents`; rail
  `position: sticky`; 272px rail beside a 760px results column; 32px between
  the filter group and Advanced options (16px body gap + the disclosure's
  16px margin, exactly the pre-T12 rail rhythm); rail height 653px, starting
  level with the results column.
- Folding the rail at 360 and then growing the window to 1280 without a
  reload: `data-open="false"`, body still `display: contents`, toggle still
  `display: none`, rail still 653px with the filters and Copy link at full
  height. The desktop reset neutralises the strip.
- A/B on the desktop rail: forcing the wrapper to `display: grid; gap: 16px`
  produced identical box numbers (rail 653px; filters top 105, Advanced
  options 631, Copy link 694; results column left 411; first card page top
  1857). Hiding it instead collapsed the rail to 17px. The wrapper is
  layout-transparent by construction and by measurement.
- Keyboard: focusing the strip and pressing Enter (trusted CDP key event)
  flips `aria-expanded` false to true, body `display: grid`, and focus stays
  on the button.
- axe-core 3.5.6 (the version `jest-axe` pins) in the live page: **0
  violations** on `/search` at 360 and 1280, dark and light. Incompletes:
  9 `color-contrast` (aria-hidden CTA arrows, status glyphs and external-link
  arrows plus fixed-overlay backgrounds axe cannot resolve) and 1
  `identical-links-same-purpose`; both pre-date T12 and are not violations.
  The light theme was applied with `documentElement.dataset.theme`, the same
  path the theme toggle uses.
- Screenshots in local temp only (not committed): collapsed, open and
  post-submit at 360 dark, desktop at 1280 dark.

### Verification

- `npm run lint` clean.
- `npm test`: 47 files, 396 tests pass (6 new: one desktop default in
  `SearchPage.test.tsx`, five mobile behaviour plus one stylesheet contract in
  `FilterRail.test.tsx`).
- `VITE_API_BASE= npm run build` succeeds.
- No router, App, trial sheet, API, backend, dependency or lockfile change.

### Intended assertion updates

- No existing `SearchPage` assertion changed. Because the body stays mounted,
  every `getByLabelText`, submit and hash-restore test finds the same controls;
  the desktop test is additive.
- New coverage: desktop default (`aria-expanded="true"` where `matchMedia` is
  absent), mobile start collapsed with the controls still in the DOM,
  open/close with focus retained, active count and "a filter change does not
  fold", submit folds, a second search folds again, and the CSS contract
  (body hidden, `[data-open]` grid, collapsed hairline, desktop toggle hidden
  and body `display: contents`).

### Left alone / limits

- No `resize` listener. CSS re-expands the rail at 1024px whatever
  `filtersOpen` says; a later shrink keeps the last choice. One source of
  truth beats a media-query listener.
- The 400ms debounced live search counts as a search submission, so the rail
  also folds when typing starts a search without Enter. Reopening is one tap
  and loses no state.
- `@media (max-width: 1023px)` leaves fractional widths between 1023px and
  1024px with the body collapse but without the extra bottom hairline; the
  desktop block starts at 1024px, matching the integer breakpoints used
  elsewhere in the file.
- Safari and Firefox were not exercised. `display: contents` on a plain
  wrapper div is the only newer CSS feature used.
- The browser pass used a local fixture API, not the live registry.

## T13 glossary page (2026-12-13)

**Principle.** The trial sheet already explains a curated term inline (T11).
T13 gives that same vocabulary a permanent, linkable surface: 21 terms, each a
neutral paraphrase with its authoritative source, related terms and a search
link. It is a reference index, not a second vocabulary and not medical advice.
The page is reachable from the footer and the sitemap but stays out of the
main nav, so the primary path (Search, Match, About) is unchanged.

### Files

- `web/src/components/GlossaryPage.tsx` (new): the page. Terms come straight
  from `lib/referenceTerms.ts`; no definition or source is re-typed, and ids
  that no longer resolve are skipped in the related list.
- `web/src/components/GlossaryPage.test.tsx` (new): seven tests (all terms,
  external source links, related anchors, search links, A-Z grouping, both
  disclaimers, axe).
- `web/src/lib/router.ts`: `glossary` added to the `Route` union,
  `ROUTE_LABELS`, `ROUTE_PATHS` and `PATH_ROUTES`. `ROUTES` (the nav array)
  stays Search/Match/About. No legacy hash alias: no `#/glossary` link ever
  existed, so `legacyRouteFromHash` is untouched.
- `web/src/lib/meta.ts`: glossary title, description and canonical path.
- `web/src/App.tsx`: renders `GlossaryPage` inside the existing
  `main`/container like About; footer gains a `Reference glossary` link.
- `web/src/App.css`: the T13 block at the end of the file (hero, notice,
  A-Z index, letter groups, terms, closing note, 768/1024 rules).
- `web/src/index.css`: `.site-footer__links` spacing only; the footer itself
  keeps its existing lines.
- `web/public/sitemap.xml`: `/glossary`, `lastmod` 2026-12-13,
  `changefreq` monthly, `priority` 0.5.
- `web/src/lib/router.test.ts`, `web/src/lib/meta.test.ts`,
  `web/src/App.test.tsx`: intended assertions below.
- `docs/logs/DESIGN.md`: this section.

### Behaviour and design

- **Route.** `/glossary` resolves directly and through the App link
  interceptor. The canonical is `https://trialscope.noblechicken.me/glossary`
  and the tab title is `Glossary of trial and health terms - TrialScope`.
  The page is a footer and sitemap entry, not a nav item; no nav link carries
  `aria-current` on it.
- **Masthead.** Same editorial sheet as About: mono kicker, display h1,
  a display statement and a lede. The h1 lives in the page, because App owns
  no page h1 (AboutPage already establishes that pattern).
- **Disclaimer.** A ruled note with a 2px strong ink border near the top
  (no danger colour, no card), and a closing `Not medical advice` section
  with a search link at the end. Both say the same thing: paraphrases are
  reference, the source is the authority, the study team decides.
- **A-Z index.** One wrapped row of mono letter links, only for letters that
  have terms (12 of 26: B C D E H I K M O P R T). Each link is a 44px target
  and jumps to `#glossary-letter-<letter>`. At 360 the row wraps to two lines
  without a scroll container.
- **Letter groups.** A display figure in its own column (2.25rem at 360,
  5rem at 768, 8rem at 1024) beside the term column, separated by hairlines.
  No cards and no grid of boxes. All 21 terms keep stable ids
  `term-<reference id>`; related links are plain `#term-<id>` anchors and
  every target exists.
- **Term row.** `h3` label, the curated definition, a mono `Source: … ↗` link
  (`target="_blank"`, `rel="noreferrer noopener"`), the related-term links,
  and `Search trials for <label> →` using `referenceHref` (the same
  `/search#q=` link the trial sheet uses).
- **No scroll reveal on terms.** Reference content must be present in the
  first frame: anchor jumps, print and axe should not depend on an
  intersection observer. During verification, the reveal transition also made
  translucent text register as a color-contrast violation, so the groups
  deliberately do not carry `data-reveal`. The route entrance still plays.
- **Sources.** The curated list cites 16 MedlinePlus (NLM) entries and 5 NCI
  Dictionary of Cancer Terms entries. Visible copy names only those two
  sources; the metadata description uses the approved brief wording, which
  also names the CDC.
- **Footer.** `Reference glossary` sits below the existing three statements;
  the colophon, the ClinicalTrials.gov attribution and the safety sentence are
  unchanged.

### Measurements

Production build (`VITE_API_BASE=`) served from `127.0.0.1:4190` by a local
static server with SPA fallback; headless Chrome 158.0.8127.109 over CDP:

- **360x800** (client width 350): page 6814px tall, horizontal overflow
  `scrollWidth - clientWidth = 0`; index 318px wide and 2 rows, overflow 0.
- **1280x900** (client width 1270): page 5696px tall, overflow 0; 72rem
  container with 40px gutters; article 1072px wide, term column 623px, so
  the measure holds.
- **Direct load** of `/glossary` in all four combinations: h1, title and
  canonical correct; 21 terms, 21 external source links, 27 related anchors,
  21 search links, 12 index links, 0 missing anchor targets, 0 duplicate ids;
  safety banner present; nav reads Search, Match, About with no active item.
- **Footer link** from `/` at 1280 dark: client-side navigation (a window
  marker survives), path `/glossary`, title and canonical update, nav and
  safety unchanged.
- **Anchor jumps**: Cancer → Chemotherapy lands at y=128 with the sticky
  header ending at y=58; the T index link lands its letter at y=133. The
  `scroll-margin-top: 8rem` keeps both clear of the header.
- **axe-core 3.5.6** default rules in the live page: **0 violations** at 360
  and 1280, dark and light. Incompletes: 22 `color-contrast` (21 aria-hidden
  search arrows plus the header CTA arrow, i.e. the pre-existing
  decorative-arrow class) and 2 `identical-links-same-purpose` (two NCI
  source links share the visible source name but point at different
  definitions). Neither is a violation; both rule classes already appear in
  T12's `/search` run.
- Screenshots in local temp only (not committed): full page at 360 and 1280,
  dark and light, plus a 360 viewport.

### Verification

- `npm run lint` clean.
- `npm test`: 48 files, 408 tests pass (12 new: 7 `GlossaryPage`, 2 `App`,
  2 `meta`, 1 `router` nav guarantee; existing router path assertions were
  extended in place).
- `VITE_API_BASE= npm run build` succeeds.
- `bash scripts/ci_md_links.sh`: all relative Markdown links resolve.
- `bash scripts/version.sh check`: VERSION and mirrors agree; no version
  bump is part of T13.
- No API, backend, dependency or lockfile change.

### Intended assertion updates

- `router.test.ts`: `routeHref('glossary')` is `/glossary`;
  `routeFromPath`/`parseRoute` accept `/glossary` and its trailing slash; a
  new test pins `ROUTES` to Search/Match/About while
  `ROUTE_LABELS.glossary` exists for metadata.
- `meta.test.ts`: the route list now includes glossary, so the uniqueness and
  canonical tests cover it; the `it.each` table gains a glossary row and a
  direct assertion pins the exact description.
- `App.test.tsx`: two additive tests (footer link and direct load); the
  existing nav-label and axe tests are unchanged and still pass.
- `GlossaryPage.test.tsx` covers the page contract without touching the
  curated data.

### Left alone / limits

- No glossary route in `ROUTES`, so `#/glossary` is not treated as a legacy
  route; only `/glossary` is supported. The route has never had a hash form.
- The page repeats the curated definitions verbatim. It does not add
  pronunciations, synonyms or clinical detail, so the source remains the only
  deeper reference.
- Related links point within the page, not to external reading; only the
  source link leaves the site.
- The 21 `Search trials for …` links share the search page's existing
  `/search#q=` state contract; nothing glossary-specific was added to search.
- The metadata description was corrected before commit to name only NCI and
  MedlinePlus, matching the curated sources; no CDC source is claimed.
- Safari and Firefox were not exercised; the page uses no newer CSS than the
  rest of the sheet (grid, flex wrap, clamp).

## T14 mobile hero height (2026-12-13)

The phone hero no longer reserves a full viewport. Below 768px it takes its
content height and starts at the top of the section, so the banner, eyebrow,
headline, lede and CTAs lead immediately and the pipeline follows about 200px
sooner. The desktop hero composition is unchanged (`min-height: calc(100dvh -
8.5rem)` and centered content remain).

Files: `web/src/index.css`. Verified in the production build at 390x844 dark:
the headline starts at y=234 instead of the previous ~400, no horizontal
overflow, and the pipeline is visible in the first screen. Existing hero tests
are structural and unchanged; the full web suite (408 tests at the time) and
build passed before the T14 commit.

## T15 demand panel (2026-12-13)

The Search page's `StatsPanel` now shows the court's demand evidence:
- six query-length bars (1, 2, 3-4, 5-8, 9-16, 17+ terms), with the long
  buckets in accent;
- the long-query share as a percentage;
- trial views, match requests and trial views per search;
- a caption that the counts are process-lifetime, aggregate-only and reset on
  restart, and that a trial view is a fetch, not a unique person.

Types: `StatsResponse.query_shapes` and `.events` are optional, so an older
server renders the panel as absent rather than empty. Files:
`web/src/api.ts`, `web/src/components/StatsPanel.tsx`,
`web/src/test/helpers.ts`, `web/src/components/StatsPanel.test.tsx`,
`web/src/App.css`, `CHANGELOG.md`.

Verified: 409 web tests, lint and build. The panel shipped in 1.3.0 and is
live; the 1.2.0 tag remains fixed.

## T16 static route shells (2026-12-13)

`/about` and `/glossary` were serving the root `index.html` to crawlers and
social unfurls, so their route titles existed only after JavaScript ran. The
build now prerenders those two shells:

- `src/lib/staticRoutes.json` is the shared source of path/title/description
  for `meta.ts` and the build script (tsconfig gains `resolveJsonModule`).
- `scripts/prerender.mjs` copies `dist/index.html` and replaces only title,
  description, canonical, OG and Twitter tags, writing
  `dist/about/index.html` and `dist/glossary/index.html`. Any missing tag aborts
  the build.
- The CloudFront viewer-request function maps exactly `/about` and `/glossary`
  to their nested shells; every other extensionless path still gets the SPA
  shell, and `/api/*` is untouched.

Verified live: `/about` and `/glossary` return their own `<title>`, canonical
and OG/twitter tags in raw HTML; `/match` and `/` still return the SPA shell;
`/api/v1/trial/NCT99999999` is still JSON 404; assets are 200. The live function
was updated through the CloudFront API and the Terraform code matches it; the
full Terraform plan still carries the unrelated EC2 replacement.

## T17 CSP-safe theme initialiser (2026-12-13)

Live browser logs showed `script-src 'self'` blocking the inline pre-paint
theme script. The palette resolver moved from `index.html` to the external
`public/theme.js`, loaded synchronously before paint. The CSP stays strict; a
light-theme visitor gets the light palette on first paint. Verified after
deploy with a real browser console: no CSP errors on `/`, `/about` or
`/glossary`; the route titles and hydration still work.

## T18 Search-first home and `/info` (2026-12-14)

The search page had become a landing page: hero, pipeline figure, stat band and
the live stats panel pushed the search field below the fold, which is the wrong
priority for a tool. `/` is now search-first — a compact `.search-hero` with the
`SearchBar` in the first viewport at 390 and 1280, results directly below — and
everything measured moved to `/info`: `PipelineSection`, `StatBand` and
`StatsPanel`. The nav is Search / Match / About / Info. `/info` has its own
route metadata, sitemap entry, prerendered shell (`dist/info/index.html`) and a
mapping in the `browspriv-spa-rewrite` viewer-request function alongside
`/about` and `/glossary`. Verified with the browser harness: one `h1` per
route, no overflow at 390/1280 in both themes, axe clean, and no stat band left
on `/`.

## T19 Reference layer v2 (2026-12-14)

Three defects from real use. First, every parsed criterion was underlined in
accent magenta, so the underline marked "this is text" rather than "this is
interactive"; `.criterion-mark` is now a neutral hairline and the accent dotted
underline is reserved for `.term-link`. Second, only the parsed list was
clickable while the registered criteria — the text a reader actually reads —
was inert; both branches of the raw segment map now render `TermText`. Third,
the vocabulary was too thin to be useful (21 terms) and the FIG. 03 hover zoom
at `scale(1.035)` was invisible; the vocabulary is now 65 cited terms and the
hover is `scale(1.15)` wide / `scale(1.06)` narrow, verified to stay inside the
viewBox. About gained a plain-language block stating the problem, what the tool
does and what it does not do.

## T20 Contrast, focus and 320 px (2026-12-14)

Measured, not eyeballed: every rendered text node was sampled against its
composited background in both themes. Input placeholders sat at 4.12:1 and form
boundaries between 1.26:1 and 1.34:1 — real WCAG failures that no axe run
reports. The fix is token-level: a `--color-control-border` role, one
`::placeholder` rule and one control-boundary rule, after which the lowest
non-disabled text is 4.92:1 and boundaries are 3.58:1 or better.

Three interaction defects fell out of the same pass. Route changes left focus
on the nav link that had just been pressed, so a keyboard user had to tab from
the header on every navigation; focus now moves to the new `h1` (with a
landmark fallback and no focus steal on first render). A closed "Advanced
options" disclosure rendered its switches anyway, because an author `display`
rule beat the UA hiding rule for `details` content — visible and tabbable while
the summary said closed. And every route overflowed at 320 px, where the header
CTA collided with the viewport edge; the CTA is now hidden below 375 px, since
the nav already carries Search.

## T21 Metadata, not-found and copy accuracy (2026-12-14)

`/match` was in the sitemap but served the home page's head: canonical `/` and
the search title. Any unfurl or non-JS crawler saw the wrong identity. It now
has its own prerendered shell like `/about`, `/info` and `/glossary`, and the
CDN function maps each known route explicitly.

Unknown paths used to render the full search page at HTTP 200 with
`index,follow` and a canonical pointing at `/` — a soft 404 with no signal. The
build now writes a 404 shell (`noindex`, self canonical) and the function sends
every unrecognised extensionless path there; the SPA renders the not-found
view. The status is still 200 at the edge because forcing 404 needs a
viewer-response function and a distribution update, which is recorded as a
residual rather than risked for a status code.

Copy was audited line by line against `/api/v1/stats` and
`docs/benchmarks/summary.md`. Five claims were wrong or misleading: "matching
over 9,000" when exactly 9,000 are indexed; the stat band presenting the
slowest query's p50 as the median; a latency panel that read as history when it
is process-lifetime; a SciFact figure in a source comment; and an About
limitations paragraph denying that matching had been evaluated on the TREC
pairs the same page cites. Performance was measured instead of guessed — FCP
188–208 ms, LCP ~388 ms, CLS 0, 193 KiB total — with the two above-the-fold
font preloads and `font-display: swap` confirmed. The remaining structural gap
is that prerendering is head-only: with JavaScript disabled the body is empty,
so first paint still waits on the 93 KiB bundle.

## T22 Static body prerender and route splitting (2026-12-14)

The head-only shells were a half-measure: crawlers saw the right title, but a
reader on a slow connection saw a blank page until 93 KiB of JavaScript
arrived. The build now renders each route with `react-dom/server` into the
shell's `#root`, in a fixed environment — dark palette, no fragment state,
collapsed filter rail, statistics panel in its loading state — so the markup is
deterministic and contains no number that the API could later contradict.

Hydration is gated by `shouldHydrate`: the prerendered DOM is adopted only when
it matches what the first client render would produce. A visit carrying search
or match state in the fragment, a light-palette visitor or an unknown path
renders fresh, which keeps hydration honest at the cost of a full render on
those visits. (Superseded 2026-12-28, see T25: state-carrying and light-palette
visits now hydrate through fixed server snapshots and update in place; only an
unknown path, or a shell with no markup, renders fresh.) Development-build tests
hydrate the real output and fail on any
`console.error`, because a mismatch that only warns in production is invisible.

Splitting came out of the same measurement. The trial sheet, the four non-home
route pages and the reference layer are now `lazy()` chunks, resolved before
hydration so the prerendered markup is never replaced by a suspense fallback.
Initial JS fell from 94.5 KiB to 65.0 KiB gzip; the largest-contentful-paint
median moved from about 500 ms to 364 ms on `/`. The trade is honest: an
in-app navigation to a page whose chunk has not been fetched shows a short
`role="status"` "Loading page…" instead of being instant.

One self-inflicted oddity was removed in the same pass. `seo_perf_audit.mjs`
counted `<title>` across the entire document, so the inline SVG titles that
name the diagrams looked like duplicate page titles; the build briefly
serialised them as `<title >` to slip past the regex. That was a workaround for
a bug in my own tool. The audit now counts inside `<head>`, and the
serialisation is gone.

## T23 Ranking explainability, and underlines that meant nothing (2026-12-14)

Every search hit already carried a per-term, per-field explanation (term,
field, tf, idf, weight, contribution) and the UI threw it away. Each result
now shows the largest field contributions and a disclosure table; concept
expansions are named separately because a half-weighted synonym is not a
literal query match. The footnote's claim that the contributions add up to the
score was checked rather than assumed: sum(contributions) / score = 1.000000 on
two live trials.

Two design faults came out of a real screenshot, which is the point of the
screenshot step. The parsed criterion spans had lost their accent underline but
kept a neutral hairline, and the inline terms were permanently dotted, so a
line like "Type 2 diabetes, type 1 diabetes, gestational diabetes" still read
as fully underlined and the accent no longer signalled anything. Both
underlines are gone at rest; a term underlines on hover or keyboard focus. The
copy that claimed parsed spans were "underlined" was fixed in the same pass.
The hover zoom, previously 1.15/1.06, is 1.35 for both drawings, which only
works because the SVG viewBoxes gained 40 units of margin per side — at 1.35
the first stage would otherwise sit at x ≈ −17 and clip.

The harness was wrong in the same way the design was: it asserted "not accent
pink" and "scale ≥ 1.1", which accepted a neutral underline and a barely
visible zoom. It now asserts no underline at rest, an underline on hover, and
scale ≥ 1.3, and it saves screenshots to `qa-shots/` so a computed style is no
longer the only evidence.

## T24 Schematic root cause and a real UI auditor (2026-12-15)

The zoom defect was not a zoom defect. Stage rectangles were unfilled and every
connector was emitted *after* the stage groups, so SVG paint order drew the
arrows over the boxes: at rest that put rules through labels, and at 1.35 the
next stage's arrow showed through the lifted box. Fixing it meant one invariant
across all four drawings — opaque stage fills, connectors and decorative rules
painted first, uniform geometry per drawing, labels that fit their box widths,
and no `<title>` tooltips (the black hover box was covering the "Check"
heading). `EligibilityFlow` columns now share `y=44, h=148`; FIG. 03 wide boxes
share `y=36, h=86` and narrow boxes `x=44, w=296`; the architecture row was
reflowed so every label fits.

The underline went too far in both directions before it was right. Every parsed
span underlined in accent failed the purpose; removing every underline made the
critical words invisible. The rule now: the terms in a trial's KEY TERMS set
carry the dotted accent underline at rest, every other term stays clickable and
underlines on hover and keyboard focus.

The larger lesson was the testing gap, so `scripts/ui_audit.mjs` now audits
routes × six widths × two themes × interaction states for overflow, clipping,
out-of-viewport elements, text and control overlap (measured with text ranges,
not block boxes), touch targets under 24 px, focus visibility and sticky-header
occlusion, SVG geometry, broken images, duplicate ids, dangling ARIA
references, console/CSP errors, failed requests and axe, with screenshots and a
deduplicated report. Its first strict run produced 1,257 lines that collapsed
into six causes — three real product bugs (clamped result titles, a dangling
`aria-controls` on the ranking panel, 24 px hit areas), two auditor bugs
(unescaped colons in React ids, full-containment focus test for a 1,987 px
scroll region) and rate-limit noise. All were fixed at the cause; the auditor
is now a gate rather than a one-off.

## T25 Hydration for state-carrying visits (2026-12-28)

T22 gated hydration on the shell matching the first client render, so a shared
`/search#q=...` link, a light-palette OS, a saved compact layout or a desktop
filter rail repainted the page fresh. The tree differed only because browser
state was read during the render. Those reads now go through
`useSyncExternalStore` with a server snapshot that reproduces the prerender
environment (`lib/theme.ts`, `lib/resultView.ts`, `lib/mediaQuery.ts`,
`lib/fragmentState.ts`, `lib/router.ts`): the hydration render is the shell and
the browser's real value applies in the re-render right after. `shouldHydrate`
now rejects only an unknown path and an empty root; a restored fragment takes
the same `runSearch` / `setForm` path as back/forward.

Review caught two defects before landing. The URL-write guard could stick
forever when a restored fragment normalised differently (`rerank=1` turned off
after a 400; comma-split conditions): it now holds the pre-restore key and
clears on the first render whose params differ. And an in-page anchor
(`#main`, `#term`) no longer wipes page state on `hashchange`. `useTheme`
follows OS palette changes until a choice is stored.

Verification: eslint clean; 60 files / 543 tests, with development-build
hydration tests for light, fragment, compact, desktop-rail and legacy-hash
visits that fail on any `console.error`; build + prerender; local-stack audits
`browser QA: OK`, `ui audit: OK` (48 API-dependent cells skipped by design),
`seo perf: PASS`, a11y report written; claims 82/82; md links OK.
