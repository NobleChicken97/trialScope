import { useCallback, useRef, useState } from 'react'
import { isAbortError, searchTrials } from '../api'
import type { SearchResponse } from '../api'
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
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const inFlight = useRef<AbortController | null>(null)

  const runSearch = useCallback(async (nextQuery: string) => {
    inFlight.current?.abort()
    const controller = new AbortController()
    inFlight.current = controller
    setQuery(nextQuery)
    setLoading(true)
    setError(null)
    try {
      const next = await searchTrials(nextQuery, PAGE_SIZE, controller.signal)
      setResponse(next)
    } catch (caught) {
      if (!isAbortError(caught)) {
        setError(caught instanceof Error ? caught.message : 'Search failed')
      }
    } finally {
      if (inFlight.current === controller) setLoading(false)
    }
  }, [])

  const results = response?.results ?? []
  const resultCountText = loading
    ? 'Searching…'
    : response
      ? `${results.length} result${results.length === 1 ? '' : 's'} for “${query}” in ${response.took_ms} ms`
      : 'Enter a search term to see trials.'

  return (
    <>
      <section className="search-section" aria-labelledby="search-heading">
        <h1 id="search-heading">Find a clinical trial</h1>
        <SearchBar onSearch={runSearch} busy={loading} />
        <Filters />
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
          No trials matched “{query}”. Try a broader term or a condition name.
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
