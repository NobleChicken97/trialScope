import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { SuggestInput } from './SuggestInput'

interface SearchBarProps {
  /** Called with the trimmed query, from Enter or the debounced input. */
  onSearch: (query: string) => void
  /** True while a search is in flight. */
  busy?: boolean
  /** Query restored from the URL; the input starts with it. */
  initialValue?: string
}

/** Delay before the typed query is searched automatically. */
const DEBOUNCE_MS = 400

/** Proven demo queries offered as one-click examples under the field. */
const TRY_QUERIES = ['diabetes', 'breast cancer', 'NCT02362607'] as const

/** Query input with a debounced live search and Enter-to-submit. */
export function SearchBar({
  onSearch,
  busy = false,
  initialValue = '',
}: SearchBarProps) {
  const [value, setValue] = useState(initialValue)
  const lastSearched = useRef(initialValue.trim())

  useEffect(() => {
    const query = value.trim()
    if (query.length < 2 || query === lastSearched.current) return
    const timer = window.setTimeout(() => {
      // Enter (or another debounce) may have submitted this query already.
      if (query === lastSearched.current) return
      lastSearched.current = query
      onSearch(query)
    }, DEBOUNCE_MS)
    return () => window.clearTimeout(timer)
  }, [value, onSearch])

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const query = value.trim()
    if (query === '') return
    lastSearched.current = query
    onSearch(query)
  }

  /** Runs one of the example queries through the same path as submit. */
  function handleTry(query: string) {
    setValue(query)
    lastSearched.current = query
    onSearch(query)
  }

  return (
    <form className="search-bar" role="search" onSubmit={handleSubmit}>
      <label className="field-label" htmlFor="trial-search">
        Search clinical trials
      </label>
      <div className="search-row">
        <SuggestInput
          id="trial-search"
          value={value}
          onChange={setValue}
          inputProps={{
            type: 'search',
            placeholder: 'e.g. breast cancer, diabetes, NCT01234567',
            maxLength: 512,
            enterKeyHint: 'search',
            'aria-describedby': 'search-hint',
          }}
        />
        <button type="submit" disabled={busy || value.trim() === ''}>
          {busy ? 'Searching…' : 'Search'}
        </button>
      </div>
      <p id="search-hint" className="hint">
        Searches run automatically as you type. Press Enter to search now.
        <span className="search-kbd">
          {' '}
          Press <kbd>/</kbd> to focus the field.
        </span>
      </p>
      <div className="try-chips" role="group" aria-label="Example searches">
        <span className="try-chips__label">Try:</span>
        {TRY_QUERIES.map((query) => (
          <button
            key={query}
            type="button"
            className="try-chip"
            aria-label={`Search for ${query}`}
            disabled={busy}
            onClick={() => handleTry(query)}
          >
            {query}
          </button>
        ))}
      </div>
    </form>
  )
}
