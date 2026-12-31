import type { SearchResult } from '../api'
import {
  eligibilitySummary,
  formatDate,
  formatEnrollment,
  highlightText,
} from '../lib/brief'
import { formatDistanceKm, formatPhase } from '../lib/format'
import { StatusBadge } from './StatusBadge'

interface CompactResultsProps {
  results: SearchResult[]
  /** Opens the trial detail view for an NCT id. */
  onOpenTrial: (nctId: string) => void
  /** Raw query, used only to highlight matching words in the title. */
  query?: string
  /** NCT ids selected for comparison; the leading Compare column renders
   *  only when `onToggleCompare` is given. */
  compareIds?: string[]
  /** Toggles this trial in the comparison selection. */
  onToggleCompare?: (nctId: string) => void
  /** The selection is full: unselected trials cannot be added. */
  compareDisabled?: boolean
}

/** Joins the first two condition names and counts the rest. */
function conditionCell(conditions: string[]): string {
  if (conditions.length === 0) return 'Not reported'
  const shown = conditions.slice(0, 2).join(', ')
  const hidden = conditions.length - 2
  return hidden > 0 ? `${shown} +${hidden}` : shown
}

/**
 * The compact result view: one ruled table for scanning many trials.
 *
 * The table keeps a readable minimum width and scrolls horizontally inside
 * its labelled region, so a phone gets a sideways table rather than a page
 * that overflows. The region itself takes focus, so a keyboard reader can
 * scroll it (WCAG 2.2 scrollable-region-focusable).
 */
export function CompactResults({
  results,
  onOpenTrial,
  query,
  compareIds,
  onToggleCompare,
  compareDisabled,
}: CompactResultsProps) {
  const compareEnabled = onToggleCompare !== undefined
  const showDistance = results.some(
    (result) => result.distance_km !== undefined,
  )
  return (
    <>
      <p className="compact-results__hint hint">
        Scroll sideways for status, dates and enrollment.
      </p>
      <div
        className="compact-results"
        role="region"
        aria-label="Compact search results"
        tabIndex={0}
      >
      <table className="compact-table">
        <caption className="visually-hidden">
          Search results, compact view
        </caption>
        <thead>
          <tr>
            {compareEnabled && (
              <th scope="col" className="compact-table__compare">
                Compare
              </th>
            )}
            <th scope="col" className="compact-table__rank">
              Rank
            </th>
            <th scope="col">Trial</th>
            <th scope="col">Status</th>
            <th scope="col">Phase</th>
            <th scope="col">Start</th>
            <th scope="col" className="compact-table__number">
              Enrollment
            </th>
            <th scope="col" className="compact-table__number">
              Criteria
            </th>
            {showDistance && (
              <th scope="col" className="compact-table__number">
                Distance
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {results.map((result, index) => {
            const eligibility = eligibilitySummary(result)
            const conditions =
              result.brief && result.brief.conditions.length > 0
                ? result.brief.conditions
                : result.conditions
            const phase = result.brief?.phase ?? result.phase
            const selected = compareIds?.includes(result.nct_id) ?? false
            return (
              <tr key={result.nct_id}>
                {compareEnabled && (
                  <td className="compact-table__compare">
                    <input
                      type="checkbox"
                      aria-label={`Compare ${result.nct_id}`}
                      checked={selected}
                      disabled={compareDisabled === true && !selected}
                      onChange={() => onToggleCompare(result.nct_id)}
                    />
                  </td>
                )}
                <th scope="row" className="compact-table__rank">
                  {String(index + 1).padStart(2, '0')}
                </th>
                <td className="compact-table__trial">
                  <button
                    type="button"
                    className="compact-table__title"
                    onClick={() => onOpenTrial(result.nct_id)}
                  >
                    {highlightText(result.title, query)}
                  </button>
                  <span className="nct-id compact-table__id">
                    {result.nct_id}
                  </span>
                  {conditions.length > 0 && (
                    <span
                      className="compact-table__conditions"
                      title={conditions.join(', ')}
                    >
                      {conditionCell(conditions)}
                    </span>
                  )}
                </td>
                <td>
                  <StatusBadge
                    status={result.brief?.status ?? result.status}
                  />
                </td>
                <td className="compact-table__nowrap">
                  {phase ? (
                    phase.trim().toUpperCase() === 'NA' ? (
                      <span aria-label="Not applicable">N/A</span>
                    ) : (
                      formatPhase(phase)
                    )
                  ) : (
                    'Not reported'
                  )}
                </td>
                <td className="compact-table__nowrap">
                  {result.brief
                    ? formatDate(result.brief.start_date, 'month')
                    : 'Not reported'}
                </td>
                <td className="compact-table__number">
                  {result.brief
                    ? formatEnrollment(result.brief.enrollment)
                    : 'Not reported'}
                </td>
                <td className="compact-table__number">
                  {eligibility ? eligibility.total : 'Not reported'}
                </td>
                {showDistance && (
                  <td className="compact-table__number">
                    {result.distance_km !== undefined
                      ? formatDistanceKm(result.distance_km)
                      : 'Not reported'}
                  </td>
                )}
              </tr>
            )
          })}
        </tbody>
      </table>
      </div>
    </>
  )
}
