import { describe, expect, it } from 'vitest'
import type { EligibleCriterion } from '../api'
import { MAX_PARSED_CRITERIA, buildEligibilitySegments } from './eligibility'

function criterion(
  id: number,
  span: [number, number],
  text = 'criterion',
): EligibleCriterion {
  return {
    id,
    polarity: 'inclusion',
    kind: 'other',
    confidence: 0.5,
    text,
    span,
  }
}

describe('buildEligibilitySegments', () => {
  it('splits the text into plain and criterion segments', () => {
    expect(
      buildEligibilitySegments('ab cd ef', [criterion(1, [3, 5]), criterion(2, [6, 8])]),
    ).toEqual([
      { text: 'ab ', criterion: null },
      { text: 'cd', criterion: 1 },
      { text: ' ', criterion: null },
      { text: 'ef', criterion: 2 },
    ])
  })

  it('keeps the whole text plain when there are no criteria', () => {
    expect(buildEligibilitySegments('abc', [])).toEqual([
      { text: 'abc', criterion: null },
    ])
    expect(buildEligibilitySegments('', [criterion(1, [0, 1])])).toEqual([])
  })

  it('skips a span that is fully inside an earlier one', () => {
    expect(
      buildEligibilitySegments('abcdef', [criterion(1, [0, 4]), criterion(2, [1, 3])]),
    ).toEqual([
      { text: 'abcd', criterion: 1 },
      { text: 'ef', criterion: null },
    ])
  })

  it('clamps an overlapping span to the unhighlighted remainder', () => {
    expect(
      buildEligibilitySegments('abcdefgh', [criterion(1, [0, 4]), criterion(2, [2, 6])]),
    ).toEqual([
      { text: 'abcd', criterion: 1 },
      { text: 'ef', criterion: 2 },
      { text: 'gh', criterion: null },
    ])
  })

  it('converts multi-byte spans', () => {
    // "é " is 3 bytes, so "x" is the span [3, 4].
    expect(
      buildEligibilitySegments('é x', [criterion(1, [3, 4])]),
    ).toEqual([
      { text: 'é ', criterion: null },
      { text: 'x', criterion: 1 },
    ])
  })

  it(`caps the highlighted criteria at ${MAX_PARSED_CRITERIA}`, () => {
    const text = 'a'.repeat(MAX_PARSED_CRITERIA + 1)
    const criteria = Array.from({ length: MAX_PARSED_CRITERIA + 1 }, (_, index) =>
      criterion(index + 1, [index, index + 1]),
    )
    const segments = buildEligibilitySegments(text, criteria)
    expect(
      segments.filter((segment) => segment.criterion !== null),
    ).toHaveLength(MAX_PARSED_CRITERIA)
    expect(segments[segments.length - 1]).toEqual({
      text: 'a',
      criterion: null,
    })
  })
})
