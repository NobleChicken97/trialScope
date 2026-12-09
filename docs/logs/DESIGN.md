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
