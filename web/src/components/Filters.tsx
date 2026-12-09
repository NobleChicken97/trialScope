import type { ChangeEvent } from 'react'
import type { FilterValues } from '../lib/filters'
import {
  FILTER_FIELDS,
  MAX_AGE_YEARS,
  MIN_AGE_YEARS,
  SEX_OPTIONS,
  activeFilters,
} from '../lib/filters'
interface FiltersProps {
  /** Selected filter values. */
  values: FilterValues
  /** The exact `q` string the next search sends to the API. */
  effectiveQuery: string
  /** Called with the full next selection when one control changes. */
  onChange: (next: FilterValues) => void
  /** Resets every filter. */
  onClear: () => void
  /**
   * Whether the control group lists the active filters itself.
   *
   * The search page owns that summary in its results header (removable
   * chips), so it renders the clear action alone here; standalone uses keep
   * the inline list.
   */
  showActiveSummary?: boolean
}
/**
 * Search filters: status, phase and country are sent as query clauses; age
 * and sex are sent as the `age_years` and `sex` request parameters.
 *
 * The fieldset is the filter rail's control group on the search page: a
 * hairline-ruled panel on desktop and a scroll-snap row on phones.
 */
export function Filters({
  values,
  effectiveQuery,
  onChange,
  onClear,
  showActiveSummary = true,
}: FiltersProps) {
  const active = activeFilters(values)
  function handleChange(key: keyof FilterValues) {
    return (event: ChangeEvent<HTMLSelectElement | HTMLInputElement>) => {
      onChange({ ...values, [key]: event.target.value })
    }
  }
  return (
    <fieldset className="filters">
      <legend className="mono-label filters__legend">Filters</legend>
      <div className="filter-grid">
        {FILTER_FIELDS.map((field) => (
          <div className="filter" key={field.id}>
            <label htmlFor={field.id}>{field.label}</label>
            <select
              id={field.id}
              value={values[field.key]}
              onChange={handleChange(field.key)}
            >
              <option value="">Any {field.label.toLowerCase()}</option>
              {field.options.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </div>
        ))}
        <div className="filter">
          <label htmlFor="filter-age">Age (years)</label>
          <input
            id="filter-age"
            type="number"
            inputMode="numeric"
            min={MIN_AGE_YEARS}
            max={MAX_AGE_YEARS}
            placeholder="Any age"
            value={values.age}
            onChange={handleChange('age')}
          />
        </div>
        <div className="filter">
          <label htmlFor="filter-sex">Sex</label>
          <select
            id="filter-sex"
            value={values.sex}
            onChange={handleChange('sex')}
          >
            <option value="">Any sex</option>
            {SEX_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>
      </div>
      <p className="hint filters__hint">
        Status, phase and country narrow the search text; age and sex are sent
        as request parameters and matched against each trial&apos;s age window
        and sex eligibility.
      </p>
      {active.length > 0 && (
        <div className="active-filters">
          {showActiveSummary && (
            <>
              <span className="active-filters-label">Active filters:</span>
              <ul className="active-filter-list">
                {active.map((filter) => (
                  <li className="active-filter" key={filter.key}>
                    {filter.label}: {filter.optionLabel}
                  </li>
                ))}
              </ul>
            </>
          )}
          <button type="button" className="clear-filters" onClick={onClear}>
            Clear filters
          </button>
        </div>
      )}
      <details className="query-debug">
        <summary>Search query (API q parameter)</summary>
        <code>{effectiveQuery === '' ? '(nothing yet)' : effectiveQuery}</code>
      </details>
    </fieldset>
  )
}
