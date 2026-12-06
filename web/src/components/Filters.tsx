import type { ChangeEvent } from 'react'
import type { FilterValues } from '../lib/filters'
import { FILTER_FIELDS, activeFilters } from '../lib/filters'

/** Explanation shown on controls the search endpoint cannot honor. */
const MATCH_ONLY_TITLE =
  'Used by match mode only: the search endpoint does not filter on this.'

/** Placeholder controls kept visible for the match-mode fields. */
const MATCH_ONLY_FIELDS = [
  {
    id: 'filter-age',
    label: 'Age',
    options: ['Any age', 'Child', 'Adult', 'Older adult'],
  },
  { id: 'filter-sex', label: 'Sex', options: ['Any sex', 'Female', 'Male'] },
]

interface FiltersProps {
  /** Selected filter values. */
  values: FilterValues
  /** The exact `q` string the next search sends to the API. */
  effectiveQuery: string
  /** Called with the full next selection when one control changes. */
  onChange: (next: FilterValues) => void
  /** Resets every filter. */
  onClear: () => void
}

/** Search filters; status, phase and country are sent as query clauses. */
export function Filters({ values, effectiveQuery, onChange, onClear }: FiltersProps) {
  const active = activeFilters(values)

  function handleChange(key: keyof FilterValues) {
    return (event: ChangeEvent<HTMLSelectElement>) => {
      onChange({ ...values, [key]: event.target.value })
    }
  }

  return (
    <fieldset className="filters">
      <legend>Filters</legend>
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
        {MATCH_ONLY_FIELDS.map((field) => (
          <div className="filter" key={field.id}>
            <label htmlFor={field.id}>{field.label}</label>
            <select
              id={field.id}
              disabled
              title={MATCH_ONLY_TITLE}
              defaultValue={field.options[0]}
            >
              {field.options.map((option) => (
                <option key={option} value={option}>
                  {option}
                </option>
              ))}
            </select>
          </div>
        ))}
      </div>

      <p className="hint">
        Status, phase and country are applied to your search. Age and sex are
        used by match mode only.
      </p>

      {active.length > 0 && (
        <div className="active-filters">
          <span className="active-filters-label">Active filters:</span>
          <ul className="active-filter-list">
            {active.map((filter) => (
              <li className="active-filter" key={filter.key}>
                {filter.label}: {filter.optionLabel}
              </li>
            ))}
          </ul>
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
