/**
 * The few corpus facts that appear in more than one place.
 *
 * The indexed-trial count shows up in the eyebrow, the headline, the lede, the
 * stat band, the route metadata and the `<head>` of `index.html`. Before this
 * module it was the literal `9,000` in thirteen places, so re-indexing would
 * have left stale numbers on whichever surface nobody remembered to edit.
 *
 * `index.html` cannot import TypeScript: it uses the `%INDEX_DOCUMENTS%` token,
 * which a small Vite plugin in `vite.config.ts` replaces at build time from
 * this same JSON file. The build fails loudly if a token survives.
 *
 * When the corpus changes, edit `siteFacts.json` only, then re-run the numbers
 * audit (`scripts/seo_perf_audit.mjs`) to confirm the pages still agree with
 * `GET /api/v1/stats`.
 */
import facts from './siteFacts.json'

/** Documents in the index, as a number. */
export const INDEX_DOCUMENTS: number = facts.indexDocuments

/** The same count as the copy writes it: `9,000`. */
export const INDEX_DOCUMENTS_LABEL: string = INDEX_DOCUMENTS.toLocaleString('en-US')

/** Registry snapshot the index was built from, `YYYY-MM-DD`. */
export const SNAPSHOT_DATE: string = facts.snapshotDate

/** Snapshot as the eyebrow writes it: `SNAPSHOT 2026-12-06`. */
export const SNAPSHOT_LABEL = `SNAPSHOT ${SNAPSHOT_DATE}`
