/**
 * Presentation helpers for the per-result ranking explanation.
 *
 * Every value produced here comes straight from the search response's
 * `explanation.terms`; nothing is inferred. `field`, `tf` and `weight` are
 * optional because older fixtures and export rows omit them, so every helper
 * tolerates missing or non-finite values rather than throwing.
 */
import type { TermExplanation } from '../api'

/** Reader-facing labels for the indexed field names the API returns. */
const FIELD_LABELS: Record<string, string> = {
  brief_title: 'Title',
  title: 'Title',
  official_title: 'Official title',
  summary: 'Summary',
  description: 'Description',
  conditions: 'Conditions',
  interventions: 'Interventions',
  eligibility: 'Eligibility',
  criteria: 'Eligibility',
}

/** Fallback for a missing field name, never an index token. */
const DEFAULT_FIELD_LABEL = 'Field'

/**
 * Maps an API field name to a reader-facing label.
 *
 * Known fields get the editorial labels above; anything else is lowercased,
 * underscores/hyphens become spaces, and the first letter is capitalised.
 * Missing or empty input returns `Field` instead of throwing.
 */
export function fieldLabel(field: string | null | undefined): string {
  const key = typeof field === 'string' ? field.trim().toLowerCase() : ''
  if (key === '') return DEFAULT_FIELD_LABEL
  const known = FIELD_LABELS[key]
  if (known !== undefined) return known
  const words = key.replace(/[_-]+/g, ' ').replace(/\s+/g, ' ').trim()
  if (words === '') return DEFAULT_FIELD_LABEL
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/**
 * One contribution's share of the result's score, clamped to 0–1.
 *
 * A zero, negative or non-finite score returns 0 so the caller can always
 * format a percentage without producing NaN or Infinity.
 */
export function contributionShare(
  contribution: number,
  score: number,
): number {
  if (
    !Number.isFinite(contribution) ||
    !Number.isFinite(score) ||
    score <= 0 ||
    contribution <= 0
  ) {
    return 0
  }
  const share = contribution / score
  if (!Number.isFinite(share)) return 0
  return Math.min(1, share)
}

/** One unique query term's combined contribution and its best field. */
export interface TopContribution {
  /** Normalized query term; one entry per distinct term. */
  term: string
  /** The field where this term contributed most. */
  field?: string
  /** Sum of this term's contributions across every field it matched. */
  contribution: number
  /** This term's summed contribution as a 0–1 share of `score`. */
  share: number
}

/**
 * The strongest distinct query terms, sorted by summed contribution.
 *
 * The API emits one row per (term, field) pair, so a single query word can
 * appear in eight rows. This collapses those rows to one entry per term,
 * keeps the field with the largest single contribution as its best field,
 * sums the term's contributions, and returns at most `count` entries.
 */
export function topContributions(
  terms: readonly TermExplanation[],
  score: number,
  count = 3,
): TopContribution[] {
  const limit = Number.isFinite(count) ? Math.max(0, Math.floor(count)) : 0
  if (limit === 0 || terms.length === 0) return []

  const grouped = new Map<
    string,
    {
      term: string
      field?: string
      contribution: number
      best: number
      order: number
    }
  >()

  terms.forEach((row, index) => {
    const contribution = Number.isFinite(row.contribution)
      ? row.contribution
      : 0
    const existing = grouped.get(row.term)
    if (existing === undefined) {
      grouped.set(row.term, {
        term: row.term,
        field: row.field,
        contribution,
        best: contribution,
        order: index,
      })
      return
    }
    existing.contribution += contribution
    if (contribution > existing.best) {
      existing.best = contribution
      existing.field = row.field
    }
  })

  return [...grouped.values()]
    .sort((left, right) => {
      if (right.contribution !== left.contribution) {
        return right.contribution - left.contribution
      }
      return left.order - right.order
    })
    .slice(0, limit)
    .map((entry) => ({
      term: entry.term,
      field: entry.field,
      contribution: entry.contribution,
      share: contributionShare(entry.contribution, score),
    }))
}

/**
 * Distinct concept-expansion terms (`weight < 1`), in first-appearance order.
 *
 * The engine sends a 0.5 weight for terms it added from a concept dictionary.
 * A reader has to see that a synonym was searched, so the component shows
 * these separately instead of blending them into the query terms.
 */
export function expansions(terms: readonly TermExplanation[]): string[] {
  const seen = new Set<string>()
  for (const row of terms) {
    if (
      typeof row.weight === 'number' &&
      Number.isFinite(row.weight) &&
      row.weight < 1 &&
      !seen.has(row.term)
    ) {
      seen.add(row.term)
    }
  }
  return [...seen]
}

/**
 * The largest single term/field contributions, not grouped by term.
 *
 * [`topContributions`] answers "which query terms mattered most", which
 * collapses a term that matched eight fields into one 100% entry and tells a
 * reader nothing about where it matched. This answers "which field matches
 * carried the score", so the summary reads `diabetes · official title 18%`.
 */
export function topFieldContributions(
  terms: readonly TermExplanation[],
  score: number,
  count = 3,
): TopContribution[] {
  const limit = Number.isFinite(count) ? Math.max(0, Math.floor(count)) : 0
  if (limit === 0 || terms.length === 0) return []

  return terms
    .map((row, order) => ({
      term: row.term,
      field: row.field,
      contribution: Number.isFinite(row.contribution) ? row.contribution : 0,
      share: contributionShare(row.contribution, score),
      order,
    }))
    .sort(
      (left, right) =>
        right.contribution - left.contribution || left.order - right.order,
    )
    .slice(0, limit)
    .map(({ term, field, contribution, share }) => ({
      term,
      field,
      contribution,
      share,
    }))
}
