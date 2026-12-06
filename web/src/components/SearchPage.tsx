import { useCallback, useRef, useState } from 'react'
import { isAbortError, searchTrials } from '../api'
import type { SearchResponse } from '../api'
import type { FilterValues } from '../lib/filters'
import { EMPTY_FILTERS, composeQuery, searchParams } from '../lib/filters'
import { Filters } from './Filters'
import { ResultCard } from './ResultCard'
import { SearchBar } from './SearchBar'
import { StatsPanel } from './StatsPanel'

/** Number of results requested per search. */
const PAGE_SIZE = 10

interface SearchPageProps {
  /** Opens the trial detail view for an NCT id. */
  onOpenTrial: (nctId: string) => void
}

/** Search mode: query bar, filters, ranked results and index statistics. */
export function SearchPage({ onOpenTrial }: SearchPageProps) {
  const [response, setResponse] = useState<SearchResponse | null>(null)
  const [query, setQuery] = useState('')
  const [filters, setFilters] = useState<FilterValues>(EMPTY_FILTERS)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const inFlight = useRef<AbortController | null>(null)

  const effectiveQuery = composeQuery(query, filters)

  const runSearch = useCallback(
    async (nextQuery: string, nextFilters: FilterValues) => {
      const effective = composeQuery(nextQuery, nextFilters)
      inFlight.current?.abort()
      setQuery(nextQuery)
      setFilters(nextFilters)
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
          PAGE_SIZE,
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

  const results = response?.results ?? []
  const resultCountText = loading
    ? 'Searching…'
    : response
      ? `${results.length} result${results.length === 1 ? '' : 's'} for “${effectiveQuery}” in ${response.took_ms} ms`
      : 'Enter a search term to see trials.'

  return (
    <>
      <section className="search-section" aria-labelledby="search-heading">
        <h1 id="search-heading">Find a clinical trial</h1>
        <SearchBar onSearch={(next) => void runSearch(next, filters)} busy={loading} />
        <Filters
          values={filters}
          effectiveQuery={effectiveQuery}
          onChange={(next) => void runSearch(query, next)}
          onClear={() => void runSearch(query, EMPTY_FILTERS)}
        />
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
