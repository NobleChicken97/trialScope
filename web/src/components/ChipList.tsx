import { useState } from 'react'

interface ChipListProps {
  /** Chip labels, in display order. */
  items: string[]
  /** Accessible name of the list. */
  label: string
  /** Chips shown before the `+N more` control (default: 12). */
  limit?: number
  /** Most chips ever shown; the rest stay collapsed (default: 12). */
  cap?: number
  /** Show the `+N more` control when the list exceeds `limit`. */
  expandable?: boolean
}

/**
 * A horizontal run of small mono chips with an optional expansion control.
 *
 * The chips are a list, not a row of text, so a screen reader announces how
 * many conditions or interventions the trial carries. Expanding reveals the
 * rest up to `cap`; it never renders an unbounded list inside a result card.
 */
export function ChipList({
  items,
  label,
  limit = 12,
  cap = 12,
  expandable = false,
}: ChipListProps) {
  const [expanded, setExpanded] = useState(false)
  if (items.length === 0) return null

  const limitShown = Math.min(items.length, limit)
  const shown = expanded ? Math.min(items.length, cap) : limitShown
  const hiddenBefore = expandable ? Math.min(items.length, cap) - limitShown : 0
  const showControl =
    expandable && (expanded ? items.length > limitShown : hiddenBefore > 0)
  const visible = items.slice(0, shown)

  return (
    <ul className="chip-row" aria-label={label}>
      {visible.map((item, index) => (
        <li className="chip" key={`${item}-${index}`}>
          {item}
        </li>
      ))}
      {showControl && (
        <li>
          <button
            type="button"
            className="chip chip--more"
            aria-expanded={expanded}
            onClick={() => setExpanded((open) => !open)}
          >
            {expanded ? 'Show fewer' : `+${hiddenBefore} more`}
          </button>
        </li>
      )}
    </ul>
  )
}
