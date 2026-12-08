import { describe, expect, it } from 'vitest'
import { byteSpanToIndices, sliceByteSpan } from './spans'

describe('byteSpanToIndices', () => {
  it('returns UTF-16 indices for a byte span', () => {
    expect(byteSpanToIndices('café 45', [6, 8])).toEqual([5, 7])
  })

  it('clamps to the text and flattens empty spans', () => {
    expect(byteSpanToIndices('abc', [1, 99])).toEqual([1, 3])
    expect(byteSpanToIndices('abc', [4, 4])).toEqual([3, 3])
  })
})

describe('sliceByteSpan', () => {
  it('slices an ASCII span', () => {
    expect(sliceByteSpan('45 year old', [0, 2])).toBe('45')
    expect(sliceByteSpan('45 year old', [3, 7])).toBe('year')
  })

  it('accounts for multi-byte characters before the span', () => {
    // "café " is 6 bytes (é is 2), so "45" starts at byte 6.
    expect(sliceByteSpan('café 45', [6, 8])).toBe('45')
  })

  it('does not split surrogate pairs', () => {
    // The emoji is 4 bytes and 2 UTF-16 units; the space adds one byte.
    expect(sliceByteSpan('👩 45', [5, 7])).toBe('45')
  })

  it('handles an empty or inverted span', () => {
    expect(sliceByteSpan('anything', [3, 3])).toBe('')
    expect(sliceByteSpan('anything', [5, 2])).toBe('')
  })

  it('clamps a span that reaches the end of the text', () => {
    expect(sliceByteSpan('abc', [1, 99])).toBe('bc')
  })
})
