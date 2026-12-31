import { useState } from 'react'
import { activeFilters } from '../lib/filters'
import {
  clearSavedSearches,
  deleteSavedSearch,
  saveSavedSearch,
  stateFromSavedSearch,
  useSavedSearches,
} from '../lib/savedSearches'
import type { SavedSearch } from '../lib/savedSearches'
import type { SearchUrlState } from '../lib/urlstate'

interface SavedSearchesProps {
  /** The search currently shown, saved when the reader clicks save. */
  state: SearchUrlState
  /** Restores a saved entry: the page re-runs its search and compare. */
  onRestore: (state: SearchUrlState) => void
}

/** Saved-on date (`YYYY-MM-DD`) for an entry, or '' when none is known. */
function savedDate(entry: SavedSearch): string {
  const date = new Date(entry.savedAt)
  return Number.isNaN(date.getTime()) ? '' : date.toISOString().slice(0, 10)
}

/** One row's meta line: active-filter count plus the saved date. */
function savedMeta(entry: SavedSearch): string {
  const count = activeFilters(stateFromSavedSearch(entry).filters).length
  const filters =
    count === 0
      ? 'No filters'
      : `${count} filter${count === 1 ? '' : 's'}`
  const date = savedDate(entry)
  return date === '' ? filters : `${filters} · Saved ${date}`
}

/**
 * Collapsible saved searches, stored only in this browser on this device.
 *
 * Sits in the results toolbar (not the filter rail) so it stays reachable
 * on a phone without opening the filters. Saving stores the current
 * search state only — query, filters, options and compare picks; never a
 * match profile or notes.
 */
export function SavedSearches({ state, onRestore }: SavedSearchesProps) {
  const entries = useSavedSearches()
  const [message, setMessage] = useState('')

  function handleSave() {
    const entry = saveSavedSearch(state)
    if (entry !== null) setMessage(`Saved search: ${entry.name}`)
  }

  function handleRestore(entry: SavedSearch) {
    setMessage(`Restored search: ${entry.name}`)
    onRestore(stateFromSavedSearch(entry))
  }

  function handleDelete(entry: SavedSearch) {
    deleteSavedSearch(entry.id)
    setMessage(`Deleted saved search: ${entry.name}`)
  }

  function handleClear() {
    clearSavedSearches()
    setMessage('Cleared all saved searches.')
  }

  return (
    <details className="saved-searches">
      <summary>{`Saved searches (${entries.length})`}</summary>
      <div className="saved-searches__panel">
        <p className="hint saved-searches__hint">
          Saved only in this browser on this device — searches are stored
          here; do not enter names or identifying details.
        </p>
        <button
          type="button"
          className="saved-searches__button"
          disabled={state.query.trim() === ''}
          onClick={handleSave}
        >
          Save current search
        </button>
        {entries.length === 0 ? (
          <p className="hint saved-searches__empty">
            No saved searches yet. Run a search, then save it here to return
            to it later.
          </p>
        ) : (
          <>
            <ul className="saved-searches__list">
              {entries.map((entry) => (
                <li key={entry.id} className="saved-searches__row">
                  <span className="saved-searches__name">{entry.name}</span>
                  <span className="saved-searches__meta">
                    {savedMeta(entry)}
                  </span>
                  <button
                    type="button"
                    className="saved-searches__button"
                    aria-label={`Restore ${entry.name}`}
                    onClick={() => handleRestore(entry)}
                  >
                    Restore
                  </button>
                  <button
                    type="button"
                    className="saved-searches__button"
                    aria-label={`Delete ${entry.name}`}
                    onClick={() => handleDelete(entry)}
                  >
                    Delete
                  </button>
                </li>
              ))}
            </ul>
            <button
              type="button"
              className="saved-searches__button"
              onClick={handleClear}
            >
              Clear all
            </button>
          </>
        )}
        <p className="hint saved-searches__status" role="status" aria-live="polite">
          {message}
        </p>
      </div>
    </details>
  )
}
