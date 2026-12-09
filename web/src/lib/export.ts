/**
 * Download helpers for result exports.
 *
 * The search endpoint serves JSON, CSV and TREC bodies; the browser should
 * save them under a TrialScope file name, so the client fetches the body and
 * starts the download itself instead of relying on Content-Disposition.
 */
import type { SearchFormat } from '../api'

/** File extension of each export format. */
const EXTENSIONS: Record<SearchFormat, string> = {
  json: 'json',
  csv: 'csv',
  trec: 'trec',
}

/** Longest query slug kept in a file name. */
const SLUG_LIMIT = 40

/**
 * File name for an export: `trialscope-<q>-<format>.<ext>`.
 *
 * The query is folded to lowercase ASCII words joined by hyphens (everything
 * else collapses into one separator), so the name is safe on every platform
 * even for queries with spaces, slashes or quotes.
 */
export function exportFilename(query: string, format: SearchFormat): string {
  const slug = query
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, SLUG_LIMIT)
    .replace(/-+$/, '')
  return `trialscope-${slug === '' ? 'search' : slug}-${format}.${EXTENSIONS[format]}`
}

/** Starts a browser download of `blob` saved as `filename`. */
export function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  document.body.appendChild(link)
  link.click()
  link.remove()
  URL.revokeObjectURL(url)
}
