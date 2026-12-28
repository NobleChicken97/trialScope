# SEO and metadata log

> Note (2026-12-28): production hosting is paused (cloud credits expired; the
> site is offline). The canonical/OG URLs below still describe the metadata
> baked into `web/dist` and are kept for the next deployment target. Local
> runs serve the same build on `127.0.0.1`; `scripts/public_smoke.py` checks
> these origin-dependent tags with `--origin` (see
> `docs/runbooks/local-testing.md`). This log is otherwise unchanged history.

- Date: 2026-12-12
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `web/index.html`, `web/src/lib/router.ts`,
  `web/src/lib/urlstate.ts`, `web/src/lib/meta.ts`,
  `web/src/lib/theme.ts`, `web/src/App.tsx`, and their tests. Icons,
  `og-image.png`, `site.webmanifest`, `robots.txt` and `sitemap.xml` existed
  in `web/public/` and were referenced, not regenerated. No infra deployment,
  no commit, no new dependency.

## Clean URL decision

The site now uses path URLs:

| Route | URL | Canonical |
| --- | --- | --- |
| Search | `/` (`/search` also resolves) | `https://trialscope.noblechicken.me/` |
| Match | `/match` | `https://trialscope.noblechicken.me/match` |
| About | `/about` | `https://trialscope.noblechicken.me/about` |

Page state stays in the URL fragment, never in a path query:

- search: `/search#q=diabetes&status=RECRUITING&phase=PHASE3&country=India&age_years=40&sex=female&k=10&rerank=1&expand=1&sort=start_date`
- match: `/match#p={"a":45,"s":"female","c":["breast cancer"]}` (compact JSON)

Reason: fragments are not sent to the origin. A path query such as
`/search?q=...` would put a condition, and `/match?p=...` a compact health
profile, into CloudFront/S3 access logs. The app already guarantees that
profiles are processed in memory and never stored; keeping state behind `#`
preserves that at the CDN layer too. Canonical and Open Graph URLs therefore
never include a fragment.

Old hash links still work. On load, the router resolves `#/match`,
`#/search?q=...` or `#/about` and calls `history.replaceState` to the clean
path, moving any state to `#q=...` / `#p=...`. `replaceState` fires no event,
so there is no redirect loop; a `hashchange` that only edits state does not
change the route or remount the page. A same-document legacy paste is
handled by the same migration.

## Static metadata in `web/index.html`

- `<title>`: `TrialScope - Search clinical trials and check eligibility`
  (57 characters).
- Description, exact:
  `Search 9,000 public ClinicalTrials.gov studies and check eligibility criteria against a profile. Free, no sign-up. Educational, not medical advice.`
- `<link rel="canonical" href="https://trialscope.noblechicken.me/">`
- `<meta name="robots" content="index,follow">`
- `lang="en"`, `color-scheme: dark light`, responsive viewport.
- Theme colour: two media-gated tags, `#0a0a0c` for dark and `#f4f1e9` for
  light. After React mounts, `applyThemeColor` keeps one active tag without a
  media query and updates it on every ThemeToggle change, so mobile browser
  chrome follows the chosen theme even when it differs from the OS.
- The two Archivo/JetBrains Mono latin preloads and the pre-paint theme script
  are unchanged.

## Per-route metadata

`web/src/lib/meta.ts` defines one title, one description and one canonical
path per route; `usePageMeta(route)` applies them after every route change by
updating existing tags (or adding a missing one):

| Route | Title | Description |
| --- | --- | --- |
| `/` | `TrialScope - Search clinical trials` | The static description above. |
| `/match` | `Check trial eligibility - TrialScope` | `Compare a de-identified profile with trial eligibility criteria and see satisfied, violated and unknown criteria. No account required.` |
| `/about` | `How TrialScope works - TrialScope` | `How TrialScope indexes ClinicalTrials.gov, ranks studies with BM25, and parses eligibility criteria. An independent educational project.` |

The hook updates `document.title`, `meta[name=description]`,
`link[rel=canonical]`, `og:title`, `og:description`, `og:url`,
`twitter:title` and `twitter:description`. Canonical and `og:url` are absolute
and fragment-free in every route.

## Social card

- `og:type` `website`, `og:site_name` `TrialScope`.
- `og:title` `TrialScope - Search clinical trials`; `og:description` the
  static description.
- `og:url` `https://trialscope.noblechicken.me/`.
- `og:image` `https://trialscope.noblechicken.me/og-image.png` (1200x630,
  101,213 bytes in the built asset), with `og:image:width` 1200,
  `og:image:height` 630 and `og:image:alt`
  `TrialScope - search 9,000 clinical trials and read the eligibility criteria.`
- `og:locale` `en_US`.
- Twitter: `summary_large_image`, matching title/description/image/alt.

The existing designed card (reticle mark, display type, magenta rule) is
referenced byte-for-byte; it was not regenerated.

## Structured data

One JSON-LD block, `@context: https://schema.org`, `@graph` of:

- `WebSite`: `name` TrialScope, `url` the canonical root,
  `description` the static description, `inLanguage` `en`.
- `SoftwareApplication`: `name` TrialScope, `url` the canonical root,
  `applicationCategory` `HealthApplication`, `operatingSystem` `Web`,
  `isAccessibleForFree` true, `offers` an `Offer` with `price` 0 and
  `priceCurrency` `USD`, `description` the static description.

No `aggregateRating`, `author` or `publisher` is claimed. The JSON parses in
`src/lib/seo.test.ts`, which also checks the fields above.

## Icons, manifest, robots and sitemap

`web/index.html` references the existing icon set:

| Tag | File | Detail |
| --- | --- | --- |
| `rel="icon"` | `/favicon.ico` | `sizes="32x32"` |
| `rel="icon"` | `/favicon.svg` | `type="image/svg+xml"` |
| `rel="icon"` | `/favicon-32.png` | `type="image/png"`, `sizes="32x32"` |
| `rel="icon"` | `/favicon-16.png` | `type="image/png"`, `sizes="16x16"` |
| `rel="apple-touch-icon"` | `/apple-touch-icon.png` | `sizes="180x180"` |
| `rel="mask-icon"` | `/safari-pinned-tab.svg` | `color="#ff2d78"` |
| `rel="manifest"` | `/site.webmanifest` | dark `theme_color`/`background_color`, three PWA icons |

`robots.txt` allows the interface, disallows `/api/`, and points at
`https://trialscope.noblechicken.me/sitemap.xml`. `sitemap.xml` lists `/`,
`/match`, `/about`, `/info` and `/glossary` with `lastmod` 2026-12-14. `/search`
is deliberately absent: it is an alias that canonicalises to `/`.

## SPA fallback evidence

Path URLs need the origin to answer unknown paths with a shell:

- CloudFront: `infra/modules/cdn/main.tf` no longer uses `custom_error_response`
  (that rewrote API 404s to HTML 200s). A viewer-request function
  `browspriv-spa-rewrite` maps `/`, `/search`, `/match`, `/about`, `/info` and
  `/glossary` to their prerendered shells and every other extensionless path to
  `/404/index.html`. `/api/*` is passed through untouched.
- The 404 shell carries `noindex` and a self canonical; the status at the edge
  is still 200, which is recorded as a residual in
  `docs/logs/SESSION-2026-12-14.md`.
- Local production check: the Vite build served from a static server with the
  same SPA fallback (unknown paths and the three routes return
  `index.html`), plus a fixture API on the same origin. This is the server
  used for every measurement below.

## Measured verification

Production build (`npm run build`) served at `http://localhost:8080`, headless
Chrome 158 over CDP.

- Direct URL loads: `/`, `/search`, `/match`, `/about` all returned 200 and
  rendered the correct `<h1>`, nav and title. The static server logged
  `GET /`, `GET /search`, `GET /match`, `GET /about` only; no page request
  carried `?`, `#`, `q=` or `p=` (fragments never reach the server).
- Titles/canonical per route matched the table above at 360 and 1280, dark
  and light.
- axe: 0 violations on `/`, `/match`, `/about` at 360 and 1280 in both
  themes (12 runs), plus 0 on search results, match results and the open
  trial sheet. The only incompletes were the pre-existing colour-contrast
  limitation on SVG `<text>` and the About measured table's
  `th-has-data-cells`.
- Horizontal overflow: 0 at 360 and 1280 on all routes in both themes; the
  icon and Open Graph assets return 200 with the expected content types (see
  `docs/logs/DESIGN.md`, T9 verification).
- Legacy links: `/#/match?p=...` became `/match#p=...` with the profile
  restored; `/#/search?q=...` became `/search#q=...` with the query and
  filter restored; Back returned to the previous page entry.

## Not verified

- A live CloudFront distribution (no deploy in this pass). The fallback
  behaviour is evidenced by the checked-in Terraform above and the local
  production server, not by a deployed URL.
- Public social-card unfurls (Facebook/Twitter/Slack) and search-engine
  indexing; no external crawler was called.
- Rich-result eligibility in Google Search Console.
