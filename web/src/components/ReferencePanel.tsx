/**
 * Non-modal reference panel for one curated term.
 *
 * It sits inside the trial sheet rather than in a dialog: the sheet is
 * already a dialog, and a nested modal would trap a second focus scope. The
 * panel is a labelled region with a heading that takes focus on open and on
 * every related-term swap, so a screen reader announces the new term once.
 * `aria-live` is deliberately absent: focusing the heading already announces
 * it, and a live region would say the same thing twice.
 */
import { useEffect, useRef } from 'react'
import type { KeyboardEvent } from 'react'
import { referenceById } from '../lib/referenceTerms'
import type { ReferenceTerm } from '../lib/referenceTerms'
import { referenceHref } from '../lib/reference'

interface ReferencePanelProps {
  /** Term currently shown. */
  term: ReferenceTerm
  /** Closes the panel; the owner restores focus. */
  onClose: () => void
  /** Swaps the panel to a related term. */
  onSelectTerm: (term: ReferenceTerm) => void
  /** Returns focus to the button that opened the panel. */
  onReturnFocus?: () => void
}

/** Definition, source, related terms and the safety note for one term. */
export function ReferencePanel({
  term,
  onClose,
  onSelectTerm,
  onReturnFocus,
}: ReferencePanelProps) {
  const headingRef = useRef<HTMLHeadingElement>(null)

  // Focus the heading on open and after a related-term swap. The heading is
  // the panel's name, so this is the single announcement of the content.
  useEffect(() => {
    headingRef.current?.focus()
  }, [term.id])

  function close() {
    onClose()
    onReturnFocus?.()
  }

  function handleKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (event.key !== 'Escape') return
    // The trial sheet also listens for Escape; stop the event here so one
    // key press closes the reference panel, not the whole sheet.
    event.stopPropagation()
    close()
  }

  const related = (term.related ?? [])
    .map((id) => referenceById(id))
    .filter((item): item is ReferenceTerm => item !== undefined)

  return (
    <section
      id="reference-panel"
      className="reference-panel"
      role="region"
      aria-label="Reference definition"
      tabIndex={-1}
      onKeyDown={handleKeyDown}
    >
      <div className="reference-panel__head">
        <p className="mono-label reference-panel__kicker">
          REFERENCE / GENERAL INFORMATION
        </p>
        <button
          type="button"
          className="icon-button reference-panel__close"
          onClick={close}
          aria-label="Close reference"
        >
          ✕
        </button>
      </div>

      <div className="reference-panel__content">
        <h3 ref={headingRef} className="reference-panel__title" tabIndex={-1}>
          {term.label}
        </h3>
        <p className="reference-panel__definition">{term.definition}</p>

        <p className="reference-panel__source">
          Source:{' '}
          <a href={term.url} target="_blank" rel="noreferrer noopener">
            {term.source} ↗
          </a>
        </p>

        {related.length > 0 && (
          <div className="reference-panel__related">
            <p className="mono-label reference-panel__related-label">
              Related terms
            </p>
            <ul className="reference-panel__related-list">
              {related.map((item) => (
                <li key={item.id}>
                  <button
                    type="button"
                    className="reference-panel__related-link"
                    onClick={() => onSelectTerm(item)}
                  >
                    {item.label}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}

        <a className="reference-panel__search" href={referenceHref(term)}>
          Search trials for {term.label}
        </a>

        <p className="reference-panel__disclaimer">
          General reference, not medical advice. The study team decides how a
          criterion applies.
        </p>
      </div>
    </section>
  )
}
