/**
 * Converts a half-open UTF-8 byte span into UTF-16 string indices.
 *
 * The server reports byte offsets, while JavaScript strings are UTF-16 code
 * units, so a naive `slice` would drift after any non-ASCII character (or
 * split a surrogate pair). The returned indices are clamped to the text; an
 * inverted or empty span slices to an empty string.
 */
export function byteSpanToIndices(
  text: string,
  span: [number, number],
): [number, number] {
  const [start, end] = span
  let bytes = 0
  let startIndex: number | null = null
  let endIndex = text.length
  let index = 0

  for (const character of text) {
    if (bytes >= end) {
      endIndex = index
      break
    }
    if (startIndex === null && bytes >= start) {
      startIndex = index
    }
    bytes += new TextEncoder().encode(character).length
    index += character.length
  }
  if (startIndex === null && bytes >= start) {
    startIndex = index
  }

  return [startIndex ?? text.length, endIndex]
}

/**
 * Converts a half-open UTF-8 byte span into a JavaScript string slice.
 *
 * See {@link byteSpanToIndices} for the offset conversion.
 */
export function sliceByteSpan(text: string, span: [number, number]): string {
  const [start, end] = byteSpanToIndices(text, span)
  return text.slice(start, end)
}
