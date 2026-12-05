import { vi } from 'vitest'
import type { SearchResponse, StatsResponse, TrialRecord } from '../api'

export const SAFETY =
  'Informational and educational project. Not a medical device and not medical advice.'

/** Minimal Response-shaped object for fetch mocks (no dependency on Node's Response). */
export function jsonResponse(body: unknown, status = 200): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
  } as unknown as Response
}

export const searchResponse: SearchResponse = {
  results: [
    {
      nct_id: 'NCT01234567',
      title: 'A study of example therapy for breast cancer',
      status: 'RECRUITING',
      phase: 'PHASE2',
      conditions: ['Breast cancer'],
      snippet: 'The trial studies <mark>breast cancer</mark> treatment.',
      score: 3.5,
      explanation: {
        terms: [
          { term: 'breast', idf: 2.1, contribution: 1.2 },
          { term: 'cancer', idf: 1.7, contribution: 0.9 },
        ],
      },
    },
  ],
  took_ms: 7,
  safety: SAFETY,
}

export const statsResponse: StatsResponse = {
  documents: 1000,
  index_version: 'v1',
  snapshot_date: '2026-11-01',
  terms: 50000,
  segments: 2,
  safety: SAFETY,
}

export const trialResponse: TrialRecord = {
  nct_id: 'NCT01234567',
  brief_title: 'A study of example therapy for breast cancer',
  status: 'RECRUITING',
  phase: 'PHASE2',
  conditions: ['Breast cancer'],
  countries: ['Belgium'],
  summary: 'A test record for the detail view.',
  eligibility_text: 'Inclusion Criteria: adults with breast cancer.',
  min_age: 6575,
  max_age: null,
  sex: 'ALL',
  study_type: 'INTERVENTIONAL',
  enrollment: 120,
  last_update_date: '2026-10-01',
  snapshot_date: '2026-11-01',
  safety: SAFETY,
}

interface ApiOverrides {
  search?: unknown
  trial?: unknown
  stats?: unknown
}

/** Stubs global fetch with routed API responses and returns the mock. */
export function mockApi(overrides: ApiOverrides = {}) {
  const fetchMock = vi.fn(
    async (input: RequestInfo | URL): Promise<Response> => {
      const url = String(input)
      if (url.includes('/api/v1/search')) {
        return jsonResponse(overrides.search ?? searchResponse)
      }
      if (url.includes('/api/v1/trial/')) {
        return jsonResponse(overrides.trial ?? trialResponse)
      }
      if (url.includes('/api/v1/stats')) {
        return jsonResponse(overrides.stats ?? statsResponse)
      }
      return jsonResponse({ error: `Unhandled request: ${url}` }, 404)
    },
  )
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}
