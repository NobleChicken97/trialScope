/**
 * Converts a half-open UTF-8 byte span into a JavaScript string slice.
 *
 * The server reports byte offsets into the notes, while JavaScript strings
 * are UTF-16 code units, so a naive `slice` would drift after any non-ASCII
 * character (or split a multi-unit character).
 */
export function sliceByteSpan(text: string, span: [number, number]): string {
  const [start, end] = span
  if (start >= end) return ''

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

  return text.slice(startIndex ?? text.length, endIndex)
}
