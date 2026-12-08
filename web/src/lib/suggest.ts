/**
 * Helpers of the search-bar autocomplete.
 *
 * Suggestions complete the token the caret is in, so the value is split on
 * whitespace and commas: "breast cancer, diab" completes "diab".
 */

/** Debounce before a suggest request is sent. */
export const SUGGEST_DEBOUNCE_MS = 250

/** Shortest token the suggest endpoint can complete. */
export const MIN_SUGGEST_CHARS = 2

/** Suggestions shown in the listbox (the array is capped again in the UI). */
export const MAX_SUGGESTIONS = 8

/** Last whitespace- or comma-delimited token of `value`, with its start index. */
export function lastToken(value: string): { text: string; start: number } {
  const match = /[^\s,]*$/.exec(value)
  const text = match?.[0] ?? ''
  return { text, start: value.length - text.length }
}

/** Replaces the last token of `value` with `term`, keeping the rest intact. */
export function completeToken(value: string, term: string): string {
  const { start } = lastToken(value)
  return `${value.slice(0, start)}${term}`
}
