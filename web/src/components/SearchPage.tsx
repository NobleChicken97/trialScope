import { useCallback, useEffect, useRef, useState } from 'react'
import { ApiError, fetchSearchExport, isAbortError, searchTrials } from '../api'
import type { SearchFormat, SearchResponse, SearchSort } from '../api'
import type { FilterValues } from '../lib/filters'
import {
  EMPTY_FILTERS,
  activeFilters,
  composeQuery,
  searchParams,
} from '../lib/filters'
import { downloadBlob, exportFilename } from '../lib/export'
import { describeApiError } from '../lib/errors'
import { HERO_EYEBROW, HERO_LEDE } from '../lib/heroCopy'
import {
  URL_WRITE_DELAY_MS,
  searchStateToParams,
  writeHashParams,
} from '../lib/urlstate'
import type { SearchUrlState } from '../lib/urlstate'
import { routeHref, NAVIGATE_EVENT } from '../lib/router'
import { useReveal } from '../lib/reveal'
import { isKnownPath } from '../lib/meta'
import { useSearchFragmentState } from '../lib/fragmentState'
import { useMediaQuery } from '../lib/mediaQuery'
import { useResultView } from '../lib/resultView'
import { AdvancedOptions } from './AdvancedOptions'
import { CompactResults } from './CompactResults'
import { CopyLinkButton } from './CopyLinkButton'
import { Filters } from './Filters'
import { NotFoundPage } from './NotFoundPage'
import { ResultCard } from './ResultCard'
import { ResultsHeader } from './ResultsHeader'
import { ResultsSkeleton } from './ResultsSkeleton'
import { SearchBar } from './SearchBar'
/** Search options carried in the URL beside the query and filters. */
interface SearchOptions {
  k: number
  rerank: boolean
  expand: boolean
  sort: SearchSort
}
/** Formats the export buttons offer, in display order. */
const EXPORT_FORMATS: SearchFormat[] = ['json', 'csv', 'trec']
/** Media query that turns the filter rail into a side column. */
const DESKTOP_RAIL_QUERY = '(min-width: 1024px)'
/** Splits URL state into the fields the page keeps in separate state. */
function optionsOf(state: SearchUrlState): SearchOptions {
  return {
    k: state.k,
    rerank: state.rerank,
    expand: state.expand,
    sort: state.sort,
  }
}
interface SearchPageProps {
  /** Opens the trial detail view for an NCT id. */
  onOpenTrial: (nctId: string) => void
}
/**
 * Search mode: a compact query hero, a sticky filter rail and ranked results.
 *
 * Search is the first thing on the page: the field sits directly below the
 * lede, in the first viewport on desktop and phone. The pipeline schematic,
 * measured stat band and index statistics live on `/info` instead.
 *
 * Desktop splits the results into a hairline-ruled rail and a results column;
 * below 1024px the rail folds to a one-line disclosure so results come before
 * the whole filter form, and its control group becomes a 2x2 grid (phones) or
 * a horizontal scroll-snap row (tablets).
 */
function SearchView({ onOpenTrial }: SearchPageProps) {
  const fragment = useSearchFragmentState()
  const urlState = fragment.state
  const urlKey = searchStateToParams(urlState).toString()
  const [response, setResponse] = useState<SearchResponse | null>(null)
  const [query, setQuery] = useState(urlState.query)
  const [filters, setFilters] = useState<FilterValues>(urlState.filters)
  const [options, setOptions] = useState<SearchOptions>(() =>
    optionsOf(urlState),
  )
  /** Remounts the search bar when a link or back/forward replaces the query. */
  const [restoreKey, setRestoreKey] = useState(0)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  /** The server answered 400 because no reranker model is loaded. */
  const [rerankUnavailable, setRerankUnavailable] = useState(false)
  /** Format of the export in flight, if any. */
  const [exporting, setExporting] = useState<SearchFormat | null>(null)
  const [exportError, setExportError] = useState<string | null>(null)
  /** True when a new response has a different result set, so only genuinely
   *  new results play the staggered entrance. */
  const [animateResults, setAnimateResults] = useState(false)
  /** Brief cards or the compact table; remembered across visits. */
  const [view, changeView] = useResultView()
  /** Mobile disclosure of the filter rail; desktop ignores it in CSS. */
  const filtersDefault = useMediaQuery(DESKTOP_RAIL_QUERY, true)
  const [filtersOverride, setFiltersOverride] = useState<boolean | null>(null)
  const filtersOpen = filtersOverride ?? filtersDefault
  const inFlight = useRef<AbortController | null>(null)
  const resultSignature = useRef('')
  const searchAlertRef = useRef<HTMLDivElement>(null)
  const exportAlertRef = useRef<HTMLDivElement>(null)
  /** Latest fields, read by the URL-sync effect without rerunning it. */
  const latest = useRef({ query, filters, options })
  latest.current = { query, filters, options }
  const effectiveQuery = composeQuery(query, filters)
  // New result sets mount new revealed elements (and remove the empty
  // state), so observe whatever the response render put on the page.
  useReveal([response])
  // A search or export failure can render below the fold on a small screen;
  // focus the alert and bring it into view so the error is not silent.
  useEffect(() => {
    const alert =
      error !== null
        ? searchAlertRef.current
        : exportError !== null
          ? exportAlertRef.current
          : null
    if (!alert) return
    alert.focus({ preventScroll: true })
    alert.scrollIntoView?.({ block: 'center', behavior: 'auto' })
  }, [error, exportError])
  const runSearch = useCallback(
    async (
      nextQuery: string,
      nextFilters: FilterValues,
      nextOptions: SearchOptions,
    ) => {
      const effective = composeQuery(nextQuery, nextFilters)
      inFlight.current?.abort()
      setQuery(nextQuery)
      setFilters(nextFilters)
      setOptions(nextOptions)
      setRerankUnavailable(false)
      // The endpoint needs free-text terms: a query made only of field
      // filters returns no results, so filters wait for a text query.
      if (nextQuery.trim() === '' || effective === '') {
        setResponse(null)
        setLoading(false)
        setError(null)
        return
      }
      const controller = new AbortController()
      inFlight.current = controller
      setLoading(true)
      setError(null)
      try {
        const next = await searchTrials(
          effective,
          nextOptions.k,
          searchParams(nextFilters),
          controller.signal,
          nextOptions,
        )
        setResponse(next)
        const signature = next.results.map((result) => result.nct_id).join('|')
        setAnimateResults(signature !== resultSignature.current)
        resultSignature.current = signature
      } catch (caught) {
        if (isAbortError(caught)) return
        // The reranker is optional on the server: a 400 while it was
        // requested means no model is loaded, so turn the toggle back off.
        if (
          nextOptions.rerank &&
          caught instanceof ApiError &&
          caught.status === 400
        ) {
          setRerankUnavailable(true)
          setOptions((current) => ({ ...current, rerank: false }))
        } else {
          // "Failed to fetch" tells a reader nothing; say what to try.
          setError(describeApiError(caught))
        }
      } finally {
        if (inFlight.current === controller) setLoading(false)
      }
    },
    [],
  )
  // Run the search the URL describes, and restore its state on back/forward
  // or a hand-edited hash. The shell renders the empty server snapshot, so a
  // shared link's state is applied here after hydration, in the same path as
  // any other restored state. Events that parse to the state already shown
  // (e.g. a stale hash change queued before mount) are ignored.
  const initialised = useRef(false)
  // Key of the state shown before a restore (the shell's empty key during
  // hydration). The URL writer waits while the fields still match it.
  const pendingUrl = useRef<string | null>(null)
  useEffect(() => {
    if (!fragment.client) return
    const currentKey = searchStateToParams({
      query: latest.current.query,
      filters: latest.current.filters,
      ...latest.current.options,
    }).toString()
    if (currentKey === urlKey) {
      pendingUrl.current = null
      if (initialised.current) return
      initialised.current = true
      void runSearch(urlState.query, urlState.filters, optionsOf(urlState))
      return
    }
    initialised.current = true
    pendingUrl.current = currentKey
    void runSearch(urlState.query, urlState.filters, optionsOf(urlState))
    setRestoreKey((key) => key + 1)
  }, [fragment, urlKey, urlState, runSearch])
  // Keep the URL in step with the state, without flooding the history. After
  // hydration the shell's empty state is not written back over a fragment
  // that has not been applied yet; once applied, the URL state is written
  // unchanged.
  useEffect(() => {
    if (!fragment.client) return
    const params = searchStateToParams({
      query,
      filters,
      ...options,
    }).toString()
    if (pendingUrl.current !== null) {
      if (params === pendingUrl.current) return
      pendingUrl.current = null
    }
    const targetHash = params === '' ? '' : `#${params}`
    const scheduledHash = window.location.hash
    const timer = window.setTimeout(() => {
      // A navigation that changed the URL since this write was scheduled
      // supersedes it; never overwrite the address the reader moved to.
      const current = window.location.hash
      if (current !== scheduledHash && current !== targetHash) return
      writeHashParams('search', new URLSearchParams(params))
    }, URL_WRITE_DELAY_MS)
    return () => window.clearTimeout(timer)
  }, [fragment, query, filters, options])
  const results = response?.results ?? []
  /** Filters and advanced switches the collapsed strip reports as active. */
  const activeFilterCount =
    activeFilters(filters).length +
    (options.rerank ? 1 : 0) +
    (options.expand ? 1 : 0)
  const filterCountClass =
    activeFilterCount === 0
      ? 'filter-rail__toggle-count'
      : 'filter-rail__toggle-count filter-rail__toggle-count--active'
  const resultSummary = loading
    ? 'Searching…'
    : response
      ? `${results.length} result${results.length === 1 ? '' : 's'} for “${effectiveQuery}” in ${response.took_ms} ms`
      : 'Enter a search term to see trials.'
  /** Flushes the pending URL write and returns the absolute link. */
  function copyLink(): string {
    writeHashParams(
      'search',
      searchStateToParams({ query, filters, ...options }),
    )
    return window.location.href
  }
  /** Fetches one export format and saves it under a TrialScope file name. */
  async function exportResults(format: SearchFormat) {
    if (effectiveQuery === '' || exporting !== null) return
    setExporting(format)
    setExportError(null)
    try {
      const blob = await fetchSearchExport(
        effectiveQuery,
        options.k,
        searchParams(filters),
        {
          rerank: options.rerank,
          expand: options.expand,
          sort: options.sort,
          format,
        },
      )
      downloadBlob(blob, exportFilename(query, format))
    } catch (caught) {
      setExportError(describeApiError(caught))
    } finally {
      setExporting(null)
    }
  }
  /** Focuses the search field; the hero's primary call to action. */
  const focusSearchField = useCallback(() => {
    const input = document.getElementById('trial-search')
    if (!(input instanceof HTMLElement)) return
    input.focus()
    // jsdom has no layout, so scrollIntoView is absent there; a browser
    // centres the field under the sticky header when it is supported.
    input.scrollIntoView?.({ block: 'center' })
  }, [])
  // `/` jumps to the search field from anywhere on the page, but never
  // steals the key from a field the reader is already typing in.
  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== '/' || event.defaultPrevented) return
      if (event.metaKey || event.ctrlKey || event.altKey) return
      const target = event.target
      if (target instanceof HTMLElement) {
        if (target.isContentEditable) return
        if (/^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName)) return
      }
      event.preventDefault()
      focusSearchField()
    }
    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [focusSearchField])
  return (
    <>
      <section className="search-hero">
        <div className="container search-hero__inner">
          <p className="mono-label search-hero__eyebrow">{HERO_EYEBROW}</p>
          <h1 className="search-hero__title" id="search-hero-title">
            Search clinical trials
          </h1>
          <p className="search-hero__lede">{HERO_LEDE}</p>
          <SearchBar
            key={restoreKey}
            initialValue={query}
            onSearch={(next) => {
              // A text search is the moment the results matter: fold the
              // mobile rail away so the first studies sit under the query.
              // Individual filter changes leave the rail open on purpose.
              if (next.trim() !== '') setFiltersOverride(false)
              void runSearch(next, filters, options)
            }}
            busy={loading}
          />
          <p className="search-hero__links">
            <a href={routeHref('about')}>How it works</a>
            <span className="search-hero__separator" aria-hidden="true">
              /
            </span>
            <a href={routeHref('match')}>Check eligibility</a>
            <span className="search-hero__separator" aria-hidden="true">
              /
            </span>
            <a href={routeHref('info')}>Measured numbers</a>
          </p>
        </div>
      </section>
      <div className="container page-content">
        <div className="search-layout">
          {/* A labelled region, not <aside>: a complementary landmark must
              not be nested inside main (axe landmark-complementary-is-top-
              level). The inner fieldset legend still names the control group. */}
          <div
            className="filter-rail"
            role="region"
            aria-label="Search filters"
            data-open={filtersOpen ? 'true' : 'false'}
          >
            {/* Below 1024px the rail folds to this strip so the results come
                before the whole filter form. The body stays mounted and the
                stylesheet collapses it: on desktop the toggle is hidden and
                the wrapper is layout-transparent, so the rail is unchanged. */}
            <button
              type="button"
              className="filter-rail__toggle"
              aria-expanded={filtersOpen}
              aria-controls="filter-rail-body"
              onClick={() => setFiltersOverride(!filtersOpen)}
            >
              <span className="filter-rail__toggle-label">Filters</span>
              <span className="filter-rail__toggle-meta">
                <span className={filterCountClass}>
                  {activeFilterCount === 0
                    ? 'No filters active'
                    : `${activeFilterCount} active`}
                </span>
                <span className="filter-rail__chevron" aria-hidden="true" />
              </span>
            </button>
            <div id="filter-rail-body" className="filter-rail__body">
              <Filters
                values={filters}
                effectiveQuery={effectiveQuery}
                onChange={(next) => void runSearch(query, next, options)}
                onClear={() => void runSearch(query, EMPTY_FILTERS, options)}
                showActiveSummary={false}
              />
              <AdvancedOptions
                values={options}
                onChange={(next) =>
                  void runSearch(query, filters, { ...options, ...next })
                }
              />
              {rerankUnavailable && (
                <p className="hint rerank-unavailable" role="status">
                  The reranker is not available on this server.
                </p>
              )}
              <CopyLinkButton getLink={copyLink} />
            </div>
          </div>
          <div className="results-column">
            <ResultsHeader
              count={response ? results.length : null}
              tookMs={response ? response.took_ms : null}
              loading={loading}
              summary={resultSummary}
              filters={filters}
              onRemoveFilter={(key) =>
                void runSearch(query, { ...filters, [key]: '' }, options)
              }
              sort={options.sort}
              onSortChange={(sort) =>
                void runSearch(query, filters, { ...options, sort })
              }
            />
            <div className="result-view">
              <span className="mono-label result-view__label">Result view</span>
              <div
                className="result-view__controls"
                role="group"
                aria-label="Result view"
              >
                <button
                  type="button"
                  className="result-view__button"
                  aria-pressed={view === 'brief'}
                  onClick={() => changeView('brief')}
                >
                  Brief
                </button>
                <button
                  type="button"
                  className="result-view__button"
                  aria-pressed={view === 'compact'}
                  onClick={() => changeView('compact')}
                >
                  Compact
                </button>
              </div>
            </div>
            <div className="export-actions" role="group" aria-label="Export results">
              <span className="mono-label export-label">Export</span>
              {EXPORT_FORMATS.map((format) => (
                <button
                  key={format}
                  type="button"
                  className="export-button"
                  disabled={effectiveQuery === '' || exporting !== null}
                  onClick={() => void exportResults(format)}
                >
                  {exporting === format
                    ? `Exporting ${format.toUpperCase()}…`
                    : `Export ${format.toUpperCase()}`}
                </button>
              ))}
            </div>
            {exportError && (
              <div
                ref={exportAlertRef}
                role="alert"
                className="error"
                tabIndex={-1}
              >
                <p className="mono-label error__label">Export failed</p>
                <p>{exportError}</p>
              </div>
            )}
            {error && (
              <div
                ref={searchAlertRef}
                role="alert"
                className="error"
                tabIndex={-1}
              >
                <p className="mono-label error__label">Search failed</p>
                <p>{error}</p>
              </div>
            )}
            {!loading && response === null && !error && (
              <div className="search-empty">
                <ol className="search-steps" data-reveal="">
                  <li className="search-step">
                    <p className="mono-label search-step__index">01</p>
                    <h2 className="search-step__title">Search the registry</h2>
                    <p className="search-step__text">
                      A condition, an intervention, or an NCT ID.
                    </p>
                  </li>
                  <li className="search-step">
                    <p className="mono-label search-step__index">02</p>
                    <h2 className="search-step__title">Read the ranked studies</h2>
                    <p className="search-step__text">
                      Status, phase and the terms that matched.
                    </p>
                  </li>
                  <li className="search-step">
                    <p className="mono-label search-step__index">03</p>
                    <h2 className="search-step__title">Check eligibility</h2>
                    <p className="search-step__text">
                      Criterion-level verdicts, including unknown.
                    </p>
                  </li>
                </ol>
                <p className="search-empty__links">
                  Read <a href={routeHref('about')}>how TrialScope works</a>, or{' '}
                  <a href={routeHref('match')}>check a profile</a> against trial
                  criteria.
                </p>
              </div>
            )}
            {response && results.length === 0 && !loading && (
              <div className="results-empty">
                <p className="mono-label results-empty__label">No matches</p>
                <p className="results-empty__title">
                  No trials matched “{effectiveQuery}”.
                </p>
                <p className="hint">
                  Try a broader term or a condition name.
                </p>
              </div>
            )}
            {loading && <ResultsSkeleton />}
            {!loading && results.length > 0 && view === 'brief' && (
              <section
                className="results"
                aria-label="Search results"
                data-animate={animateResults ? 'true' : undefined}
              >
                {results.map((result, index) => (
                  <ResultCard
                    key={result.nct_id}
                    result={result}
                    rank={index + 1}
                    onOpenTrial={onOpenTrial}
                    query={query}
                  />
                ))}
              </section>
            )}
            {!loading && results.length > 0 && view === 'compact' && (
              <CompactResults
                results={results}
                onOpenTrial={onOpenTrial}
                query={query}
              />
            )}
          </div>
        </div>
      </div>
    </>
  )
}

/**
 * The pathname, kept in step with the back/forward buttons and with the app's
 * own `navigate` helper.
 *
 * `useRoute` re-renders only when the route changes, so moving from one
 * unknown path to another - or from an unknown path back to `/` - would leave
 * the previous view on screen. This watches the path itself, not the route.
 */
function useCurrentPathname(): string {
  const [pathname, setPathname] = useState(() => window.location.pathname)
  useEffect(() => {
    function sync() {
      setPathname(window.location.pathname)
    }
    window.addEventListener('popstate', sync)
    window.addEventListener(NAVIGATE_EVENT, sync)
    return () => {
      window.removeEventListener('popstate', sync)
      window.removeEventListener(NAVIGATE_EVENT, sync)
    }
  }, [])
  return pathname
}

/**
 * Search route entry point.
 *
 * The router resolves an unrecognised path to the search route, so the address
 * is checked here: a real search page for `/` and `/search`, and a not-found
 * view for anything else. Without it a typo rendered a working search page
 * under a URL that does not exist.
 */
export function SearchPage({ onOpenTrial }: SearchPageProps) {
  const pathname = useCurrentPathname()
  if (!isKnownPath(pathname)) return <NotFoundPage path={pathname} />
  return <SearchView onOpenTrial={onOpenTrial} />
}
