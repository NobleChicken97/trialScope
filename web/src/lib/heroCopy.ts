/**
 * Copy and measured numbers for the search-page hero.
 *
 * Kept out of the component module so fast refresh keeps working (a module
 * that exports both data and components opts out of it), and so the page and
 * its tests read the same strings.
 *
 * Every number is quoted from docs/benchmarks/summary.md; the exact rows are
 * named beside each value. No figure here is invented. The corpus size and
 * snapshot date come from `siteFacts.ts` so every surface agrees.
 */
import {
  INDEX_DOCUMENTS_LABEL,
  SNAPSHOT_LABEL,
} from './siteFacts'

/** Eyebrow facts: registry, corpus size and snapshot (docs/logs/CP3.md). */
export const HERO_EYEBROW_PREFIX =
  `CLINICALTRIALS.GOV · ${INDEX_DOCUMENTS_LABEL} STUDIES INDEXED ·`

/** The date stays unbroken when the eyebrow wraps on phones. */
export const HERO_EYEBROW_DATE = SNAPSHOT_LABEL

/** The full eyebrow as one string, for copy assertions. */
export const HERO_EYEBROW = `${HERO_EYEBROW_PREFIX} ${HERO_EYEBROW_DATE}`

/** Headline line one. */
export const HERO_LINE_ONE = `Search ${INDEX_DOCUMENTS_LABEL} trials.`

/** Headline line two: 4.1 ms is the slowest p50 across queries (CP8.md). */
export const HERO_LINE_TWO = 'Rank in 4.1 ms.'

/** One-line description: search plus eligibility matching, built from scratch. */
export const HERO_LEDE =
  `Full-text search and criterion-level eligibility matching across ${INDEX_DOCUMENTS_LABEL} ` +
  'public trial records, built from scratch.'

/**
 * The four measured numbers for the accent band.
 *
 * - 9,000 trials: summary.md "Index and corpus", citing docs/logs/CP3.md.
 * - 4.1 ms: summary.md "Latency"; p50 across queries is 0.3-4.1 ms
 *   (docs/logs/CP8.md), so the band shows the slowest measured p50 and says
 *   so in the label: it is an upper bound over queries, not the median p50.
 * - 0.67: summary.md "Retrieval quality"; ours 0.6715 nDCG@10 on SciFact vs
 *   Lucene BM25 0.6789. The caption carries the baseline.
 * - 96.4%: summary.md "Eligibility parser"; negation accuracy 96.0-96.4%,
 *   parser v2 (docs/logs/CP14-16-parser-v2.md).
 */
export const HERO_STATS = [
  { value: INDEX_DOCUMENTS_LABEL, label: 'Trials indexed' },
  { value: '4.1 ms', label: 'P50, slowest query' },
  { value: '0.67', label: 'nDCG@10, SciFact (Lucene 0.68)' },
  { value: '96.4%', label: 'Negation accuracy, parser v2' },
] as const
