import { describe, expect, it } from 'vitest'
import { ApiError } from '../api'
import { UNREACHABLE_MESSAGE, describeApiError } from './errors'

/**
 * The page shows whatever this returns under a heading that already names the
 * failure ("Search failed", "Export failed"), so the text has to say what to do
 * rather than repeat the browser's `TypeError: Failed to fetch`.
 */

describe('describeApiError', () => {
  it('replaces a transport failure with an actionable sentence', () => {
    expect(describeApiError(new TypeError('Failed to fetch'))).toBe(
      UNREACHABLE_MESSAGE,
    )
    expect(UNREACHABLE_MESSAGE).toMatch(/could not be reached/i)
    expect(UNREACHABLE_MESSAGE).toMatch(/check your connection/i)
    expect(UNREACHABLE_MESSAGE).not.toMatch(/failed to fetch/i)
  })

  it('treats any non-API error as a transport failure', () => {
    expect(describeApiError(new Error('boom'))).toBe(UNREACHABLE_MESSAGE)
    expect(describeApiError('weird')).toBe(UNREACHABLE_MESSAGE)
    expect(describeApiError(undefined)).toBe(UNREACHABLE_MESSAGE)
  })

  it('keeps the API wording of a request error', () => {
    expect(describeApiError(new ApiError('age_years must be positive', 400))).toBe(
      'age_years must be positive',
    )
    expect(describeApiError(new ApiError('trial not found', 404))).toBe(
      'trial not found',
    )
  })

  it('names the status when the server itself failed', () => {
    const message = describeApiError(new ApiError('internal error', 503))
    expect(message).toMatch(/HTTP 503/)
    expect(message).toMatch(/try again/i)
  })
})
