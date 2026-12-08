/**
 * Slicing of the registered eligibility text for the parsed-criteria panel.
 *
 * The trial detail endpoint returns parsed criteria with UTF-8 byte spans into
 * the same eligibility text the record carries. This module turns the text and
 * the criteria into an ordered list of segments so the view can highlight each
 * criterion while keeping every unparsed remainder as plain text.
 */

import type { EligibleCriterion } from '../api'
import { byteSpanToIndices } from './spans'

/** Cap on the parsed criteria rendered, mirroring the server's limit. */
export const MAX_PARSED_CRITERIA = 500

/** One slice of the eligibility text: a criterion span or plain text. */
export interface EligibilitySegment {
  /** The slice of source text. */
  text: string
  /** 1-based criterion number, or `null` for unparsed text. */
  criterion: number | null
}

/**
 * Splits `text` into plain and criterion segments.
 *
 * Criteria keep their server order for numbering, are capped at
 * {@link MAX_PARSED_CRITERIA}, and are laid out by span start. A span that is
 * invalid, empty or fully inside an earlier one is skipped in the text (its
 * list entry stays); an overlapping span is clamped to the unhighlighted
 * remainder, so highlighted regions never overlap.
 */
export function buildEligibilitySegments(
  text: string,
  criteria: EligibleCriterion[],
): EligibilitySegment[] {
  if (text === '') return []

  const ordered = criteria
    .slice(0, MAX_PARSED_CRITERIA)
    .map((criterion, index) => ({ criterion, number: index + 1 }))
    .sort(
      (a, b) =>
        a.criterion.span[0] - b.criterion.span[0] || a.number - b.number,
    )

  const segments: EligibilitySegment[] = []
  let cursor = 0

  for (const { criterion, number } of ordered) {
    const [start, end] = byteSpanToIndices(text, criterion.span)
    const from = Math.max(start, cursor)
    if (end <= from) continue
    if (from > cursor) {
      segments.push({ text: text.slice(cursor, from), criterion: null })
    }
    segments.push({ text: text.slice(from, end), criterion: number })
    cursor = end
  }

  if (cursor < text.length) {
    segments.push({ text: text.slice(cursor), criterion: null })
  }
  return segments
}
