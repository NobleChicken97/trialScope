/** Placeholder rows: enough to read as a list without pretending to be one. */
const SKELETON_ROWS = 3
/**
 * Card-shaped loading placeholder.
 *
 * It repeats the real entry's geometry (mono gutter, title, metadata and
 * snippet lines) so the list does not jump when the response arrives. The
 * whole block is decorative: the results header's live region already
 * announces that a search is running.
 */
export function ResultsSkeleton({ rows = SKELETON_ROWS }: { rows?: number }) {
  return (
    <div className="results results--skeleton" aria-hidden="true">
      {Array.from({ length: rows }, (_, index) => (
        <div className="result-card result-card--skeleton" key={index}>
          <div className="result-card__gutter">
            <span className="skeleton-bar skeleton-bar--rank" />
            <span className="skeleton-bar skeleton-bar--id" />
          </div>
          <div className="result-card__body">
            <span className="skeleton-bar skeleton-bar--title" />
            <span className="skeleton-bar skeleton-bar--meta" />
            <span className="skeleton-bar skeleton-bar--line" />
            <span className="skeleton-bar skeleton-bar--line skeleton-bar--short" />
          </div>
        </div>
      ))}
    </div>
  )
}
