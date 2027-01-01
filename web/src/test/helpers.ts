import { vi } from 'vitest'
import type {
  MatchResponse,
  ResultBrief,
  SearchResponse,
  StatsResponse,
  TrialRecord,
} from '../api'

export const SAFETY =
  'Informational and educational project. Not a medical device and not medical advice.'

/** The only affirmative sentence the match API may produce. */
export const MATCH_WORDING =
  'may be eligible based on the information provided'

/** Minimal Response-shaped object for fetch mocks (no dependency on Node's Response). */
export function jsonResponse(body: unknown, status = 200): Response {
  const text = typeof body === 'string' ? body : JSON.stringify(body)
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
    text: async () => text,
    blob: async () => new Blob([text]),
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
          {
            term: 'breast',
            field: 'title',
            idf: 2.1,
            tf: 2,
            contribution: 1.2,
            weight: 1,
          },
          {
            term: 'cancer',
            field: 'summary',
            idf: 1.7,
            tf: 3,
            contribution: 0.9,
            weight: 1,
          },
        ],
      },
      brief: {
        status: 'RECRUITING',
        phase: 'PHASE2',
        study_type: 'INTERVENTIONAL',
        start_date: '2019-08-26',
        completion_date: '2021-07',
        last_update_date: '2026-11-01',
        enrollment: 1234,
        countries: ['United States'],
        conditions: ['Breast cancer'],
        interventions: [{ name: 'Example therapy', type: 'DRUG' }],
        summary: 'A registry summary of the example therapy trial.',
        criteria: { inclusion: 12, exclusion: 3, low_confidence: 1 },
        age_min_days: 6575,
        age_max_days: null,
        sex: 'ALL',
        healthy_volunteers: false,
        primary_outcomes: ['Overall survival'],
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
  latency: {
    p50_ms: 2.5,
    p95_ms: 12,
    p99_ms: 40,
    count: 100,
    buckets: [
      [5, 40],
      [10, 70],
      [25, 90],
      [50, 99],
      [100, 100],
    ],
  },
  query_shapes: {
    total: 20,
    buckets: [
      { label: '1', count: 8 },
      { label: '2', count: 5 },
      { label: '3-4', count: 3 },
      { label: '5-8', count: 2 },
      { label: '9-16', count: 1 },
      { label: '17+', count: 1 },
    ],
  },
  events: {
    trial_views: 5,
    match_requests: 2,
  },
  safety: SAFETY,
}

const matchBrief: ResultBrief = {
  status: 'RECRUITING',
  phase: 'PHASE2',
  study_type: 'INTERVENTIONAL',
  start_date: '2020-01',
  completion_date: '2024-12',
  last_update_date: '2026-11-01',
  enrollment: 240,
  countries: ['Belgium', 'France'],
  conditions: ['Breast cancer'],
  interventions: [{ name: 'Example therapy', type: 'DRUG' }],
  summary: 'A registry summary of the matched trial.',
  criteria: { inclusion: 14, exclusion: 4, low_confidence: 2 },
  age_min_days: 6575,
  age_max_days: 27394,
  sex: 'ALL',
  healthy_volunteers: false,
  primary_outcomes: ['Progression-free survival'],
}

export const matchResponse: MatchResponse = {
  likely_eligible: [
    {
      nct_id: 'NCT01000001',
      title: 'A study of example therapy for breast cancer',
      verdict: 'likely_eligible',
      unknown_count: 1,
      violated_count: 0,
      explanation: [
        {
          line: '#1 [Age] Satisfied (confidence 0.90, profile field age): age 45 is within 18-75',
          text: 'Age between 18 and 75 years',
          kind: 'age',
        },
        {
          line: '#2 [Condition] Unknown (confidence 0.80, profile field conditions): condition "breast cancer" was not found in the profile',
          text: 'Diagnosis of breast cancer',
          kind: 'condition',
        },
      ],
      safety: SAFETY,
      brief: matchBrief,
    },
  ],
  possibly_eligible: [
    {
      nct_id: 'NCT01000002',
      title: 'A study of another therapy for diabetes',
      verdict: 'possibly_eligible',
      unknown_count: 1,
      violated_count: 0,
      explanation: [
        {
          line: '#3 [LabValue] Unknown (confidence 0.70, profile field labs): creatinine was not provided',
          text: 'Creatinine below 1.5 mg/dL',
          kind: 'lab_value',
        },
      ],
      safety: SAFETY,
      brief: {
        ...matchBrief,
        conditions: ['Type 2 diabetes'],
        enrollment: 80,
        countries: ['United States'],
      },
    },
  ],
  likely_ineligible: [
    {
      nct_id: 'NCT01000003',
      title: 'A study of a third therapy for asthma',
      verdict: 'likely_ineligible',
      unknown_count: 0,
      violated_count: 1,
      explanation: [
        {
          line: '#4 [Condition] Violated (confidence 0.95, profile field conditions): required condition "asthma" is absent',
          text: 'Diagnosis of asthma',
          kind: 'condition',
        },
      ],
      safety: SAFETY,
      brief: {
        ...matchBrief,
        conditions: ['Asthma'],
        enrollment: 60,
        countries: ['Germany'],
      },
    },
  ],
  extracted: [],
  wording: MATCH_WORDING,
  safety: SAFETY,
  took_ms: 12,
}

export const trialResponse: TrialRecord = {
  nct_id: 'NCT01234567',
  brief_title: 'A study of example therapy for breast cancer',
  status: 'RECRUITING',
  phase: 'PHASE2',
  conditions: ['Breast cancer'],
  countries: ['Belgium'],
  summary: 'A test record for the detail view.',
  description:
    'A longer registry description used by the trial sheet. It keeps enough text to read as a paragraph while staying distinct from the summary above.',
  eligibility_text: 'Inclusion Criteria: adults with breast cancer.',
  eligible_criteria: [
    {
      id: 1,
      polarity: 'inclusion',
      kind: 'age',
      confidence: 0.9,
      text: 'adults',
      span: [20, 26],
    },
    {
      id: 2,
      polarity: 'inclusion',
      kind: 'condition',
      confidence: 0.82,
      text: 'breast cancer',
      span: [32, 45],
    },
  ],
  min_age: 6575,
  max_age: null,
  sex: 'ALL',
  study_type: 'INTERVENTIONAL',
  enrollment: 120,
  healthy_volunteers: false,
  start_date: '2018-12-14',
  completion_date: '2024-12-31',
  last_update_date: '2026-10-01',
  snapshot_date: '2026-11-01',
  interventions: [
    {
      name: 'Example therapy',
      type: 'DRUG',
      description: 'A test drug given once daily.',
    },
  ],
  // A RESULT link, an untyped link, and a malformed PMID the panel must drop.
  references: [
    { pmid: '36778595', type: 'RESULT' },
    { pmid: '12345678', type: null },
    { pmid: 'not-a-pmid', type: 'BACKGROUND' },
  ],
  arms: [
    {
      label: 'Example therapy arm',
      type: 'EXPERIMENTAL',
      description: 'Participants receive the example therapy.',
      intervention_names: ['DRUG: Example therapy'],
    },
  ],
  outcomes: [
    {
      kind: 'primary',
      measure: 'Overall survival',
      time_frame: 'From enrolment to 24 months',
      description:
        'The proportion of participants alive at 24 months. This description is deliberately long so the trial sheet puts it behind a disclosure control while keeping every word in the document.',
    },
    {
      kind: 'secondary',
      measure: 'Quality of life',
      time_frame: 'Week 12',
      description: 'A short questionnaire score.',
    },
  ],
  safety: SAFETY,
}

interface ApiOverrides {
  /**
   * Body of GET /api/v1/search, or a router keyed by the request URL for
   * stubs that answer differently per query.
   */
  search?: unknown | ((url: string) => unknown)
  /** HTTP status of the search response (default 200). */
  searchStatus?: number
  /** Body of GET /api/v1/suggest (default: no suggestions). */
  suggest?: unknown
  match?: unknown
  extract?: unknown
  trial?: unknown
  stats?: unknown
}

/** Stubs global fetch with routed API responses and returns the mock. */
export function mockApi(overrides: ApiOverrides = {}) {
  const fetchMock = vi.fn(
    async (
      input: RequestInfo | URL,
      init?: RequestInit,
    ): Promise<Response> => {
      const url = String(input)
      const method = init?.method ?? 'GET'
      if (url.includes('/api/v1/search')) {
        const body =
          typeof overrides.search === 'function'
            ? overrides.search(url)
            : (overrides.search ?? searchResponse)
        return jsonResponse(body, overrides.searchStatus ?? 200)
      }
      if (url.includes('/api/v1/suggest')) {
        return jsonResponse(
          overrides.suggest ?? { suggestions: [], took_ms: 0, safety: SAFETY },
        )
      }
      if (url.includes('/api/v1/profile/extract')) {
        return jsonResponse(overrides.extract ?? { extracted: [], safety: SAFETY })
      }
      if (url.includes('/api/v1/match')) {
        return method === 'POST'
          ? jsonResponse(overrides.match ?? matchResponse)
          : jsonResponse({ error: 'match requires POST' }, 405)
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
