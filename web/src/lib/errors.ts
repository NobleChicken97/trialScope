/**
 * Reader-facing text for a failed API call.
 *
 * A request that never reaches a server - offline, DNS failure, a blocked
 * request, a proxy refusing the connection - rejects `fetch` with a bare
 * `TypeError: Failed to fetch`. That string used to land in the page's error
 * panel verbatim, under a heading that already says "Search failed": it names
 * neither the service nor anything the reader can do. This module turns the
 * failure into one sentence that says what happened and what to try next.
 *
 * Server-side messages are kept: they are written for a reader by the API
 * (crates/server), and the 4xx ones describe the request the client sent.
 */
import { ApiError } from '../api'

/** Shown when the request never reached the API at all. */
export const UNREACHABLE_MESSAGE =
  'The trial service could not be reached. Check your connection, then try again.'

/** Statuses whose own message is more useful than a generic sentence. */
const READER_FACING_STATUSES = new Set([400, 403, 404, 413, 422])

/**
 * One sentence describing a failed request, safe to show in an error panel.
 *
 * @param error Whatever the rejected promise threw.
 */
export function describeApiError(error: unknown): string {
  if (error instanceof ApiError) {
    if (READER_FACING_STATUSES.has(error.status)) return error.message
    return `The trial service is having trouble right now (HTTP ${error.status}). Try again in a moment.`
  }
  return UNREACHABLE_MESSAGE
}
