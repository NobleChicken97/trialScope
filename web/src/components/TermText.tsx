/**
 * Criterion text with recognized reference terms turned into inline buttons.
 *
 * Everything that is not a term stays a plain text node, in the original
 * order and with the original characters. The component renders no HTML
 * string and no markup from the record, so registry text can never inject
 * elements into the sheet.
 */
import { useMemo } from 'react'
import type { ReactNode } from 'react'
import type { ReferenceTerm } from '../lib/referenceTerms'
import { findReferenceTerms } from '../lib/reference'

interface TermTextProps {
  /** The exact text to display. */
  text: string
  /** Opens the reference panel for a term, anchored on the pressed button. */
  onSelect: (term: ReferenceTerm, trigger: HTMLButtonElement) => void
  /** Id of the term whose panel is open, so one row shows its state. */
  activeId?: string | null
  /**
   * Ids of the terms that are key for this trial (the KEY TERMS chips).
   * Those keep a visible dotted underline at rest so the critical words stand
   * out; every other term stays clickable but underlines only on hover/focus.
   */
  emphasisIds?: readonly string[]
}

/** Plain text with a button for every recognized term. */
export function TermText({
  text,
  onSelect,
  activeId = null,
  emphasisIds,
}: TermTextProps) {
  // The registry text is now matched in every raw segment too, so cache the
  // scan per text: opening the reference panel re-renders the sheet.
  const matches = useMemo(() => findReferenceTerms(text), [text])
  const emphasised = useMemo(
    () => new Set(emphasisIds ?? []),
    [emphasisIds],
  )
  if (matches.length === 0) return <>{text}</>

  const nodes: ReactNode[] = []
  let cursor = 0
  for (const match of matches) {
    if (match.start > cursor) nodes.push(text.slice(cursor, match.start))
    const selected = activeId === match.term.id
    const key = emphasised.has(match.term.id)
    nodes.push(
      <button
        key={`${match.term.id}-${match.start}`}
        type="button"
        className={key ? 'term-link term-link--key' : 'term-link'}
        data-term={match.term.id}
        aria-label={`Open reference: ${match.term.label}`}
        aria-expanded={selected}
        aria-controls={selected ? 'reference-panel' : undefined}
        onClick={(event) => onSelect(match.term, event.currentTarget)}
      >
        {text.slice(match.start, match.end)}
      </button>,
    )
    cursor = match.end
  }
  if (cursor < text.length) nodes.push(text.slice(cursor))
  return <>{nodes}</>
}
