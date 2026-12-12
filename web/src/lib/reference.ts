/**
 * Reference-term matcher for the trial sheet.
 *
 * The curated vocabulary in `lib/referenceTerms.ts` is matched against displayed
 * criterion text. A match is a reading aid, not a clinical concept
 * extraction: unknown phrases stay plain, and the study team still decides
 * what a criterion means.
 *
 * Matching rules:
 * - case-insensitive, on a whole-word boundary;
 * - a hyphen or a letter/digit next to the candidate means it is part of a
 *   larger word (`cancerous`, `non-cancer`), so it does not match;
 * - the leftmost candidate wins, and at one start the longest alias wins, so
 *   `type 2 diabetes` is one match rather than two;
 * - matches never overlap and come back sorted by start;
 * - offsets always refer to the original string, so the caller can render
 *   the exact text around every match.
 */
import { REFERENCE_TERMS } from './referenceTerms'
import type { ReferenceTerm } from './referenceTerms'

/** One recognized term and its half-open span in the source text. */
export interface TermMatch {
  term: ReferenceTerm
  /** Inclusive UTF-16 offset of the first character. */
  start: number
  /** Exclusive UTF-16 offset after the last character. */
  end: number
}

/** Characters that make an adjacent hyphenated token one larger word. */
const WORD_CHAR = /[-\p{L}\p{N}]/u

/** Escape a literal alias for use inside a RegExp. */
function escapePattern(alias: string): string {
  return alias.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

interface AliasPattern {
  term: ReferenceTerm
  pattern: RegExp
}

/** One case-insensitive pattern per alias, built once per module load. */
const ALIAS_PATTERNS: readonly AliasPattern[] = REFERENCE_TERMS.flatMap(
  (term) =>
    term.aliases.map((alias) => ({
      term,
      pattern: new RegExp(escapePattern(alias), 'gi'),
    })),
)

/** True when `char` would make a neighbouring candidate part of a word. */
function isWordChar(char: string | undefined): boolean {
  return char !== undefined && WORD_CHAR.test(char)
}

/**
 * Every curated term in `text`, leftmost first and non-overlapping.
 *
 * The returned offsets index the original string exactly; nothing is
 * normalized, so a caller may rebuild the text by interleaving the spans.
 */
export function findReferenceTerms(text: string): TermMatch[] {
  if (text === '') return []

  const candidates: TermMatch[] = []
  for (const { term, pattern } of ALIAS_PATTERNS) {
    pattern.lastIndex = 0
    let found: RegExpExecArray | null
    while ((found = pattern.exec(text)) !== null) {
      const start = found.index
      const end = start + found[0].length
      const before = start > 0 ? text[start - 1] : undefined
      const after = end < text.length ? text[end] : undefined
      if (!isWordChar(before) && !isWordChar(after)) {
        candidates.push({ term, start, end })
      }
      // Re-arm one character in, so a shorter candidate nested inside a
      // longer alias is still seen and can lose to it in the length sort.
      pattern.lastIndex = start + 1
    }
  }

  candidates.sort(
    (a, b) =>
      a.start - b.start || b.end - b.start - (a.end - a.start),
  )

  const matches: TermMatch[] = []
  let consumed = 0
  for (const candidate of candidates) {
    if (candidate.start < consumed) continue
    matches.push(candidate)
    consumed = candidate.end
  }
  return matches
}

/** Unique terms found across `texts`, in first-seen order. */
export function referenceTermsInTexts(
  texts: readonly string[],
): ReferenceTerm[] {
  const seen = new Set<string>()
  const terms: ReferenceTerm[] = []
  for (const text of texts) {
    for (const match of findReferenceTerms(text)) {
      if (seen.has(match.term.id)) continue
      seen.add(match.term.id)
      terms.push(match.term)
    }
  }
  return terms
}

/** In-app search URL for a reference term. */
export function referenceHref(term: ReferenceTerm): string {
  return `/search#q=${encodeURIComponent(term.searchQuery ?? term.label)}`
}
