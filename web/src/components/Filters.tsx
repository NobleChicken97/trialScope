interface FilterField {
  id: string
  label: string
  options: string[]
}

/**
 * The filters the product layer will offer (PRD 7.8). The public API v1 only
 * accepts `q` and `k`, so these controls are rendered disabled instead of
 * sending parameters the server would ignore.
 */
const FIELDS: FilterField[] = [
  { id: 'filter-status', label: 'Status', options: ['Any status', 'Recruiting', 'Completed', 'Terminated'] },
  { id: 'filter-phase', label: 'Phase', options: ['Any phase', 'Phase 1', 'Phase 2', 'Phase 3', 'Phase 4'] },
  { id: 'filter-country', label: 'Country', options: ['Any country', 'United States', 'Belgium', 'Germany'] },
  { id: 'filter-age', label: 'Age', options: ['Any age', 'Child', 'Adult', 'Older adult'] },
  { id: 'filter-sex', label: 'Sex', options: ['Any sex', 'Female', 'Male'] },
]

const COMING_SOON = 'Coming soon: the API does not support this filter yet.'

/** Disabled placeholder filters, with an explanation that is visible to all users. */
export function Filters() {
  return (
    <fieldset className="filters">
      <legend>Filters</legend>
      <div className="filter-grid">
        {FIELDS.map((field) => (
          <div className="filter" key={field.id}>
            <label htmlFor={field.id}>{field.label}</label>
            <select id={field.id} disabled title={COMING_SOON} defaultValue={field.options[0]}>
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
        Filters are coming soon. The current API supports free-text search
        only.
      </p>
    </fieldset>
  )
}
