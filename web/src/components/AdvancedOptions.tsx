/** Search switches shown by the advanced options disclosure. */
export interface AdvancedOptionsValues {
  /** Rescore the top candidates with the reranker. */
  rerank: boolean
  /** Expand query concepts before retrieval. */
  expand: boolean
}
interface AdvancedOptionsProps {
  /** Current switch values. */
  values: AdvancedOptionsValues
  /** Called with the full next selection when one control changes. */
  onChange: (next: AdvancedOptionsValues) => void
}
/**
 * Collapsible search options: the reranker and concept-expansion toggles.
 *
 * Result order is not here: the sort control sits inline in the results
 * header, where the order it changes is visible. Closed by default so the
 * common search stays simple.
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
      </div>
      <p className="hint">
        Rerank and expand change which trials are retrieved. Reranking needs a
        reranker model on the server.
      </p>
    </details>
  )
}
