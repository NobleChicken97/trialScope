/** Display helpers shared by the result card and the trial detail view. */

const STATUS_LABELS: Record<string, string> = {
  ACTIVE_NOT_RECRUITING: 'Active, not recruiting',
  COMPLETED: 'Completed',
  ENROLLING_BY_INVITATION: 'Enrolling by invitation',
  NOT_YET_RECRUITING: 'Not yet recruiting',
  RECRUITING: 'Recruiting',
  SUSPENDED: 'Suspended',
  TERMINATED: 'Terminated',
  UNKNOWN: 'Unknown',
  WITHDRAWN: 'Withdrawn',
}

/** Normalizes a registry status string to an uppercase key. */
export function statusKey(status: string | null | undefined): string {
  if (!status) return 'UNKNOWN'
  return status.trim().toUpperCase().replace(/[\s-]+/g, '_')
}

/** Human-readable status label. */
export function formatStatus(status: string | null | undefined): string {
  const key = statusKey(status)
  const label = STATUS_LABELS[key]
  if (label) return label
  return key
    .toLowerCase()
    .replace(/_/g, ' ')
    .replace(/^./, (first) => first.toUpperCase())
}

/** Human-readable phase label ("PHASE2" -> "Phase 2"). */
export function formatPhase(phase: string | null | undefined): string {
  if (!phase || phase.trim() === '' || phase.trim().toUpperCase() === 'NA') {
    return 'Not applicable'
  }
  // One replacement handles both spellings: the case-insensitive pattern
  // already consumes a leading "PHASE" and its optional space. A second
  // replace matched the result again and inserted a second space.
  return phase.trim().replace(/^phase\s*/i, 'Phase ')
}

/** Formats an age stored in days as years, e.g. 6575 -> "18 years". */
export function formatAge(days: number | null | undefined): string {
  if (days === null || days === undefined) return 'Not specified'
  const years = days / 365.25
  const rounded = Math.round(years * 10) / 10
  return `${rounded} ${rounded === 1 ? 'year' : 'years'}`
}

/** Formats a distance in kilometres with one decimal, as the server sends it. */
export function formatDistanceKm(distanceKm: number): string {
  return `${distanceKm.toFixed(1)} km`
}

/** Formats a sex value from the registry. */
export function formatSex(sex: string | null | undefined): string {
  switch ((sex ?? '').toUpperCase()) {
    case 'ALL':
      return 'All'
    case 'FEMALE':
      return 'Female'
    case 'MALE':
      return 'Male'
    default:
      return sex ?? 'Not specified'
  }
}
