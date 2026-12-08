import type { SearchSort } from '../api'

/** Search switches shown by the advanced options disclosure. */
export interface AdvancedOptionsValues {
  /** Rescore the top candidates with the reranker. */
  rerank: boolean
  /** Expand query concepts before retrieval. */
  expand: boolean
  /** Order of the returned result pool. */
  sort: SearchSort
}

/** Selectable result orders, with display labels. */
const SORT_OPTIONS: Array<{ value: SearchSort; label: string }> = [
  { value: 'relevance', label: 'Relevance' },
  { value: 'start_date', label: 'Start date (newest first)' },
  { value: 'enrollment', label: 'Enrollment (largest first)' },
]

interface AdvancedOptionsProps {
  /** Current switch values. */
  values: AdvancedOptionsValues
  /** Called with the full next selection when one control changes. */
  onChange: (next: AdvancedOptionsValues) => void
}

/**
 * Collapsible search options: reranker and concept-expansion toggles plus
 * the result order. Closed by default so the common search stays simple.
 */
export function AdvancedOptions({ values, onChange }: AdvancedOptionsProps) {
  return (
    <details className="advanced-options">
      <summary>Advanced options</summary>
      <div className="advanced-grid">
        <label className="toggle">
          <input
            type="checkbox"
            checked={values.rerank}
            onChange={(event) =>
              onChange({ ...values, rerank: event.target.checked })
            }
          />
          Rerank results
        </label>
        <label className="toggle">
          <input
            type="checkbox"
            checked={values.expand}
            onChange={(event) =>
              onChange({ ...values, expand: event.target.checked })
            }
          />
          Expand query
        </label>
        <div className="filter">
          <label htmlFor="search-sort">Sort by</label>
          <select
            id="search-sort"
            value={values.sort}
            onChange={(event) =>
              onChange({ ...values, sort: event.target.value as SearchSort })
            }
          >
            {SORT_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>
      </div>
      <p className="hint">
        Rerank and expand change which trials are retrieved; sort only
        reorders the returned results. Reranking needs a reranker model on
        the server.
      </p>
    </details>
  )
}
