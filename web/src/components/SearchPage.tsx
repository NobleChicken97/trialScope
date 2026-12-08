import { useCallback, useEffect, useRef, useState } from 'react'
import { isAbortError, searchTrials } from '../api'
import type { SearchResponse } from '../api'
import type { FilterValues } from '../lib/filters'
import { EMPTY_FILTERS, composeQuery, searchParams } from '../lib/filters'
import {
  URL_WRITE_DELAY_MS,
  hashParams,
  searchStateFromParams,
  searchStateToParams,
  writeHashParams,
} from '../lib/urlstate'
import type { SearchUrlState } from '../lib/urlstate'
import { CopyLinkButton } from './CopyLinkButton'
import { Filters } from './Filters'
import { ResultCard } from './ResultCard'
import { SearchBar } from './SearchBar'
import { StatsPanel } from './StatsPanel'

/** Search options carried in the URL beside the query and filters. */
interface SearchOptions {
  k: number
  rerank: boolean
  expand: boolean
}

/** Splits URL state into the fields the page keeps in separate state. */
function optionsOf(state: SearchUrlState): SearchOptions {
  return { k: state.k, rerank: state.rerank, expand: state.expand }
}

/** Reads the search state described by the current hash. */
function readSearchState(): SearchUrlState {
  return searchStateFromParams(hashParams(window.location.hash))
}

interface SearchPageProps {
  /** Opens the trial detail view for an NCT id. */
  onOpenTrial: (nctId: string) => void
}

/** Search mode: query bar, filters, ranked results and index statistics. */
export function SearchPage({ onOpenTrial }: SearchPageProps) {
  const [initial] = useState(readSearchState)
  const [response, setResponse] = useState<SearchResponse | null>(null)
  const [query, setQuery] = useState(initial.query)
  const [filters, setFilters] = useState<FilterValues>(initial.filters)
  const [options, setOptions] = useState<SearchOptions>(() => optionsOf(initial))
  /** Remounts the search bar when a link or back/forward replaces the query. */
  const [restoreKey, setRestoreKey] = useState(0)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const inFlight = useRef<AbortController | null>(null)

  const effectiveQuery = composeQuery(query, filters)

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
        )
        setResponse(next)
      } catch (caught) {
        if (!isAbortError(caught)) {
          setError(caught instanceof Error ? caught.message : 'Search failed')
        }
      } finally {
        if (inFlight.current === controller) setLoading(false)
      }
    },
    [],
  )

  // Re-run the search that a reloaded or shared link describes.
  const mounted = useRef(false)
  useEffect(() => {
    if (mounted.current) return
    mounted.current = true
    void runSearch(initial.query, initial.filters, optionsOf(initial))
  }, [initial, runSearch])

  // Back/forward and hand-edited hashes restore the state they describe.
  // Events that parse to the state already shown (e.g. a stale hash change
  // queued before mount) are ignored.
  useEffect(() => {
    function handleHashChange() {
      const next = readSearchState()
      const current = searchStateToParams({ query, filters, ...options })
      if (searchStateToParams(next).toString() === current.toString()) return
      void runSearch(next.query, next.filters, optionsOf(next))
      setRestoreKey((key) => key + 1)
    }
    window.addEventListener('hashchange', handleHashChange)
    return () => window.removeEventListener('hashchange', handleHashChange)
  }, [query, filters, options, runSearch])

  // Keep the URL in step with the state, without flooding the history.
  useEffect(() => {
    const params = searchStateToParams({ query, filters, ...options })
    const timer = window.setTimeout(
      () => writeHashParams('search', params),
      URL_WRITE_DELAY_MS,
    )
    return () => window.clearTimeout(timer)
  }, [query, filters, options])

  const results = response?.results ?? []
  const resultCountText = loading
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

  return (
    <>
      <section className="search-section" aria-labelledby="search-heading">
        <h1 id="search-heading">Find a clinical trial</h1>
        <SearchBar
          key={restoreKey}
          initialValue={query}
          onSearch={(next) => void runSearch(next, filters, options)}
          busy={loading}
        />
        <Filters
          values={filters}
          effectiveQuery={effectiveQuery}
          onChange={(next) => void runSearch(query, next, options)}
          onClear={() => void runSearch(query, EMPTY_FILTERS, options)}
        />
        <CopyLinkButton getLink={copyLink} />
      </section>

      <p className="result-count" role="status" aria-live="polite">
        {resultCountText}
      </p>

      {error && (
        <p role="alert" className="error">
          {error}
        </p>
      )}

      {response && results.length === 0 && !loading && (
        <p className="empty-state">
          No trials matched “{effectiveQuery}”. Try a broader term or a
          condition name.
        </p>
      )}

      <section className="results" aria-label="Search results">
        {results.map((result) => (
          <ResultCard
            key={result.nct_id}
            result={result}
            onOpenTrial={onOpenTrial}
          />
        ))}
      </section>

      <StatsPanel />
    </>
  )
}
