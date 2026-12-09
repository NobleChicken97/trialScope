import { useId, useState } from 'react'
import type { MatchEntry } from '../api'
import { formatKind, isUnknown, parseCriterionLine } from '../lib/criteria'
import type { CriterionLine } from '../lib/criteria'

/** Characters of criterion text shown before the expand toggle. */
const TEXT_LIMIT = 140

/**
 * Visible glyph for each three-valued result. The word beside it always
 * carries the meaning; the glyph is decoration and aria-hidden.
 */
const RESULT_GLYPHS: Record<string, string> = {
  Satisfied: '✓',
  Violated: '×',
  Unknown: '?',
}

/** Original criterion text, truncated with an expand toggle when long. */
function CriterionText({ text }: { text: string }) {
  const [expanded, setExpanded] = useState(false)
  if (text === '') return null
  if (text.length <= TEXT_LIMIT) {
    return <p className="criterion-text">{text}</p>
  }
  return (
    <p className="criterion-text">
      {expanded ? text : `${text.slice(0, TEXT_LIMIT)}…`}{' '}
      <button
        type="button"
        className="link-button"
        aria-expanded={expanded}
        onClick={() => setExpanded((value) => !value)}
      >
        {expanded ? 'Show less' : 'Show full text'}
      </button>
    </p>
  )
}

/** One criterion with its kind, confidence, result, text and reason. */
function CriterionRow({ line }: { line: CriterionLine }) {
  const resultClass = line.result.toLowerCase()
  const glyph = RESULT_GLYPHS[line.result] ?? '·'
  return (
    <li className="criterion-row">
      <p className="criterion-head">
        {line.id !== '' && <span className="criterion-id">#{line.id}</span>}
        <span className="criterion-kind">{formatKind(line.kind)}</span>
        <span className={`criterion-result criterion-result--${resultClass}`}>
          <span className="criterion-glyph" aria-hidden="true">
            {glyph}
          </span>
          <span className={`result-badge result-badge--${resultClass}`}>
            {line.result}
          </span>
        </span>
        {line.confidence !== '' && (
          <span className="confidence-chip criterion-confidence">
            confidence {line.confidence}
          </span>
        )}
        {line.profileField !== 'none' && (
          <span className="criterion-field">field {line.profileField}</span>
        )}
      </p>
      <CriterionText text={line.text} />
      <p className="criterion-reason">{line.reason}</p>
    </li>
  )
}

/** One matched trial as a hairline row with an expandable criterion list. */
export function MatchResultCard({ entry }: { entry: MatchEntry }) {
  const [open, setOpen] = useState(false)
  const titleId = useId()
  const panelId = useId()

  const lines = entry.explanation.map(parseCriterionLine)
  const unknown = lines.filter(isUnknown)
  const decided = lines.filter((line) => !isUnknown(line))

  return (
    <article className="match-card" aria-labelledby={titleId}>
      <p className="match-card__meta">
        <span className="nct-id">{entry.nct_id}</span>
        <span className="match-figure">
          <span className="mono-label">Violated</span>
          <span className="match-figure__value">{entry.violated_count}</span>
        </span>
        <span className="match-figure">
          <span className="mono-label">Unknown</span>
          <span className="match-figure__value">{entry.unknown_count}</span>
        </span>
      </p>

      <h3 id={titleId} className="match-card-title">
        {entry.title || 'Untitled trial'}
      </h3>

      <button
        type="button"
        className="criteria-toggle"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onClick={() => setOpen((value) => !value)}
      >
        {open ? 'Hide criteria' : 'Show criteria'}
      </button>

      {open && (
        <div id={panelId} className="criteria-panel">
          <h4>Criteria evaluated</h4>
          {decided.length === 0 ? (
            <p className="hint">No criterion could be decided.</p>
          ) : (
            <ul className="criterion-list" aria-label="Evaluated criteria">
              {decided.map((line, index) => (
                <CriterionRow key={`${line.id}-${index}`} line={line} />
              ))}
            </ul>
          )}

          {unknown.length > 0 && (
            <section
              className="unknown-group"
              aria-labelledby={`${panelId}-unknown`}
            >
              <h4 id={`${panelId}-unknown`}>
                Unknown criteria ({unknown.length})
              </h4>
              <ul className="criterion-list" aria-label="Unknown criteria">
                {unknown.map((line, index) => (
                  <CriterionRow key={`${line.id}-${index}`} line={line} />
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </article>
  )
}
