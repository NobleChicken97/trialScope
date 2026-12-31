import type { SearchSort } from '../api'
import type { FilterValues } from '../lib/filters'
import { activeFilters } from '../lib/filters'
/** Selectable result orders, with display labels. */
const SORT_OPTIONS: Array<{ value: SearchSort; label: string }> = [
  { value: 'relevance', label: 'Relevance' },
  { value: 'start_date', label: 'Start date (newest first)' },
  { value: 'enrollment', label: 'Enrollment (largest first)' },
]
interface ResultsHeaderProps {
  /** Results in the current response; null before the first response. */
  count: number | null
  /** Server-measured request time, when a response has arrived. */
  tookMs: number | null
  /** True while a search is in flight. */
  loading: boolean
  /**
   * The full sentence the live region announces: count, query and latency.
   * It is the accessible source of truth for the visual figures below.
   */
  summary: string
  /** Selected filter values, rendered as removable chips. */
  filters: FilterValues
  /** Clears one filter and re-searches. */
  onRemoveFilter: (key: keyof FilterValues) => void
  /** Current result order. */
  sort: SearchSort
  /** Called with the next result order. */
  onSortChange: (sort: SearchSort) => void
  /** Label of the active proximity point, shown as a removable chip. */
  geoLabel?: string
  /** Clears the proximity point and re-searches. */
  onRemoveGeo?: () => void
  /** Offers ordering by distance; only meaningful with a proximity point. */
  showDistanceSort?: boolean
}
/**
 * The results stat strip: count in display type over a mono label, the
 * latency readout, the sort control and the active filters as mono chips.
 *
 * The visible figures are decorative; the live region carries the complete
 * sentence for assistive technology, so a screen reader hears the count once
 * with its query and measured latency.
 */
export function ResultsHeader({
  count,
  tookMs,
  loading,
  summary,
  filters,
  onRemoveFilter,
  sort,
  onSortChange,
  geoLabel,
  onRemoveGeo,
  showDistanceSort = false,
}: ResultsHeaderProps) {
  const active = activeFilters(filters)
  const settled = count !== null && !loading
  return (
    <div className="results-header">
      <div className="results-header__summary">
        <p className="mono-label results-header__label">Results</p>
        {settled ? (
          <>
            <p className="results-header__figure" aria-hidden="true">
              <span className="results-header__count">{count}</span>
              <span className="mono-label results-header__unit">
                {count === 1 ? 'trial' : 'trials'}
              </span>
            </p>
            {tookMs !== null && (
              <p className="mono-label results-header__latency" aria-hidden="true">
                {tookMs < 1 ? '<1' : Math.round(tookMs)} ms
              </p>
            )}
            <p
              className="result-count visually-hidden"
              role="status"
              aria-live="polite"
            >
              {summary}
            </p>
          </>
        ) : (
          <p
            className="result-count results-header__status"
            role="status"
            aria-live="polite"
          >
            {summary}
          </p>
        )}
      </div>
      <div className="results-header__controls">
        <label
          className="mono-label results-header__sort-label"
          htmlFor="search-sort"
        >
          Sort by
        </label>
        <select
          id="search-sort"
          className="results-header__sort"
          value={sort}
          onChange={(event) => onSortChange(event.target.value as SearchSort)}
        >
          {SORT_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
          {showDistanceSort && (
            <option value="distance">Distance (nearest first)</option>
          )}
        </select>
      </div>
      {(active.length > 0 || geoLabel !== undefined) && (
        <ul className="active-chips" aria-label="Active filters">
          {geoLabel !== undefined && (
            <li>
              <button
                type="button"
                className="active-chip"
                aria-label={`Remove nearby filter: ${geoLabel}`}
                onClick={onRemoveGeo}
              >
                <span className="active-chip__label">{geoLabel}</span>
                <span className="active-chip__remove" aria-hidden="true">
                  ×
                </span>
              </button>
            </li>
          )}
          {active.map((filter) => (
            <li key={filter.key}>
              <button
                type="button"
                className="active-chip"
                aria-label={`Remove filter: ${filter.label}: ${filter.optionLabel}`}
                onClick={() => onRemoveFilter(filter.key)}
              >
                <span className="active-chip__label">
                  {filter.label}: {filter.optionLabel}
                </span>
                <span className="active-chip__remove" aria-hidden="true">
                  ×
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
