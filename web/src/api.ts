/**
 * Typed client for the TrialScope public API v1.
 *
 * Contract (crates/server/src/routes.rs):
 * - GET /api/v1/search?q=&k=&age_years=&sex=
 * - POST /api/v1/match
 * - GET /api/v1/trial/{nct_id}
 * - GET /api/v1/stats
 *
 * Every JSON response carries a safety statement field. The base URL comes
 * from VITE_API_BASE and defaults to the local development server.
 */

/** Base URL of the API, without a trailing slash. */
const API_BASE = (import.meta.env.VITE_API_BASE ?? 'http://localhost:8080').replace(
  /\/+$/,
  '',
)

/**
 * One term's contribution to one document's score in one field.
 *
 * A free-text term produces one entry per field it occurs in, so the entries
 * for a document sum to its score (crates/server/src/search.rs). `field`,
 * `tf` and `weight` are optional here because the export path and older
 * fixtures omit them; the search response always sends all six keys.
 */
export interface TermExplanation {
  /** The normalized query term; a phrase joined with spaces. */
  term: string
  /** Indexed field the contribution was scored in (`title`, `summary`, ...). */
  field?: string
  /** Inverse document frequency of the term over the whole index. */
  idf: number
  /** Term frequency in `field` (phrase occurrences for a phrase entry). */
  tf?: number
  /** Weighted BM25F contribution of the term in this field. */
  contribution: number
  /** Query weight: `1.0` for query terms, `0.5` for concept-expanded terms. */
  weight?: number
}

/** One reranker feature's contribution to a result's final score. */
export interface RerankerFeature {
  /** Feature name from the serving contract (`bm25_score`, ...). */
  name: string
  /** Feature value of this candidate. */
  value: number
  /** Signed contribution of the feature to the score. */
  contribution: number
}

/** Reranker output for one result, present only when reranking ran. */
export interface RerankerExplanation {
  /** Raw `LambdaMART` score: the final ranking score of the result. */
  score: number
  /** Strongest feature contributions, by absolute value (capped at 5). */
  top_features: RerankerFeature[]
}

/** Per-term ranking explanation of one result. */
export interface Explanation {
  terms: TermExplanation[]
  /** Reranker score and its top features, when reranking ran. */
  reranker?: RerankerExplanation
}

/**
 * Structured summary of a trial, returned beside a search hit or match entry.
 *
 * The server builds it from the stored record so the client can render a
 * brief without a second request. Every field is nullable: the registry does
 * not carry all of them for every trial. This is an additive field, so older
 * servers that do not send it still produce valid responses.
 */
export interface ResultBrief {
  /** Recruitment status, as stored (`RECRUITING`). */
  status: string | null
  /** Phase string, as stored (`PHASE2`). */
  phase: string | null
  /** Study type, as stored (`INTERVENTIONAL`). */
  study_type: string | null
  /** ISO start date: `YYYY`, `YYYY-MM` or `YYYY-MM-DD`. */
  start_date: string | null
  /** ISO completion date, in the same forms as `start_date`. */
  completion_date: string | null
  /** ISO date of the last registry update. */
  last_update_date: string | null
  /** Number of participants the record reports. */
  enrollment: number | null
  /** Country names the trial runs in. */
  countries: string[]
  /** Condition names. */
  conditions: string[]
  /** Interventions with their registry type, when stated. */
  interventions: Array<{ name: string; type: string | null }>
  /** Registry summary paragraph. */
  summary: string | null
  /** Parsed-criterion counts from the eligibility rule set. */
  criteria: { inclusion: number; exclusion: number; low_confidence: number }
  /** Minimum age in days, as stored. */
  age_min_days: number | null
  /** Maximum age in days, as stored. */
  age_max_days: number | null
  /** Sex the trial accepts (`ALL`, `FEMALE`, `MALE`). */
  sex: string | null
  /** Whether the registry accepts healthy volunteers. */
  healthy_volunteers: boolean | null
  /** Primary outcome measure names. */
  primary_outcomes: string[]
}

/** One ranked search hit. */
export interface SearchResult {
  /** ClinicalTrials.gov identifier. */
  nct_id: string
  /** Brief registry title. */
  title: string
  /** Recruitment status, when known. */
  status: string | null
  /** Phase string, when known. */
  phase: string | null
  /** Condition names. */
  conditions: string[]
  /** Best-window snippet with `<mark>` highlights. */
  snippet: string
  /** Final ranking score: BM25F-lite, or the reranker score when reranking ran. */
  score: number
  /** Per-term ranking explanation. */
  explanation: Explanation
  /** Structured summary for the brief card; absent on older servers. */
  brief?: ResultBrief | null
  /**
   * Distance in kilometres (one decimal) from the search point (`lat`/`lon`)
   * to this trial's nearest geo-complete site. Present only when the request
   * carried `lat` and `lon` and the trial has such a site; a plain search
   * filter value, never an eligibility signal.
   */
  distance_km?: number
}

/** Body of GET /api/v1/search. */
export interface SearchResponse {
  results: SearchResult[]
  /** Wall-clock time spent on the request. */
  took_ms: number
  /** Safety statement. */
  safety: string
  /**
   * Spelling correction offered only when a JSON search returns no
   * results and a correction exists. The server never rewrites results
   * with it; the caller decides whether to search the corrected query.
   */
  did_you_mean?: {
    corrected_query: string
    corrections: Array<{
      from: string
      to: string
      distance: number
      doc_freq: number
    }>
  }
}

/** Request latency summary derived from the server's duration histogram. */
export interface Latency {
  /** Estimated 50th percentile, in milliseconds. */
  p50_ms: number
  /** Estimated 95th percentile, in milliseconds. */
  p95_ms: number
  /** Estimated 99th percentile, in milliseconds. */
  p99_ms: number
  /** Total requests observed. */
  count: number
  /** `[upper bound in ms, cumulative count]` per finite bucket. */
  buckets: Array<[number, number]>
}

/** One fixed query-length bucket in `/api/v1/stats`. */
export interface QueryShapeBucket {
  /** Fixed label (`1`, `2`, `3-4`, `5-8`, `9-16`, `17+`). */
  label: string
  /** Successful searches in this bucket since process start. */
  count: number
}

/** Aggregate search demand by query length. */
export interface QueryShapes {
  /** Sum of the bucket counts. */
  total: number
  /** Six fixed buckets, in server order. */
  buckets: QueryShapeBucket[]
}

/** Aggregate demand counters from `/api/v1/stats`. */
export interface DemandEvents {
  /** Successful trial-detail views. */
  trial_views: number
  /** Successful match requests. */
  match_requests: number
}

/** Body of GET /api/v1/stats. */
export interface StatsResponse {
  /** Number of indexed documents. */
  documents: number
  /** Index version from the manifest. */
  index_version: string
  /** Registry snapshot date. */
  snapshot_date: string
  /** Dictionary entries, summed over segments. */
  terms: number
  /** Number of segments. */
  segments: number
  /** Request latency summary from the duration histogram. */
  latency: Latency
  /** Aggregate query-length demand; absent on older servers. */
  query_shapes?: QueryShapes
  /** Aggregate trial-view/match demand; absent on older servers. */
  events?: DemandEvents
  /** Safety statement. */
  safety: string
}

/** Error body returned by the API for 4xx/5xx responses. */
export interface ErrorResponse {
  error: string
  safety: string
}

/**
 * Full normalized trial record returned by GET /api/v1/trial/{nct_id}.
 *
 * The server returns the stored record as-is (plus `safety`), so unknown
 * fields are allowed and most fields are optional here.
 */
export interface TrialRecord {
  nct_id: string
  brief_title?: string
  official_title?: string
  status?: string | null
  phase?: string | null
  conditions?: string[]
  countries?: string[]
  summary?: string
  description?: string
  eligibility_text?: string
  /** Minimum age in days, as stored by the registry. */
  min_age?: number | null
  /** Maximum age in days, as stored by the registry. */
  max_age?: number | null
  sex?: string
  study_type?: string
  enrollment?: number
  healthy_volunteers?: boolean
  /** ISO start date, in the form the registry stores. */
  start_date?: string | null
  /** ISO completion date, in the form the registry stores. */
  completion_date?: string | null
  last_update_date?: string
  snapshot_date?: string
  /** Outcomes in record order, each with kind, measure and description. */
  outcomes?: Array<{
    kind?: string
    measure?: string
    time_frame?: string
    description?: string
  }>
  /** Registry arm definitions. */
  arms?: Array<{
    label?: string
    type?: string
    description?: string
    intervention_names?: string[]
  }>
  interventions?: Array<{
    name?: string
    type?: string
    description?: string
  }>
  /**
   * Publications linked in the registry record, identifiers only. Absent or
   * empty when the record links no publications; a linked publication is not
   * a statement that it reports this trial's results.
   */
  references?: Array<{ pmid?: string; type?: string | null }>
  /** Parsed eligibility criteria, capped at 500 and sorted by span start. */
  eligible_criteria?: EligibleCriterion[]
  /** Structured summary, when the server includes one for this endpoint. */
  brief?: ResultBrief | null
  /** Safety statement added by the server. */
  safety?: string
  [field: string]: unknown
}

/**
 * One parsed eligibility criterion of a trial, returned beside the record.
 *
 * The server sorts the list by span start and caps it at 500 entries.
 */
export interface EligibleCriterion {
  /** Identifier unique within the trial's rule set. */
  id: number
  /** Whether the criterion includes or excludes patients. */
  polarity: 'inclusion' | 'exclusion'
  /** Criterion kind, on-disk spelling (`age`, `lab_value`, ...). */
  kind: string
  /** Parser confidence in `0.0..=1.0`. */
  confidence: number
  /** Original criterion text. */
  text: string
  /** UTF-8 byte span `[start, end]` of the criterion in the eligibility text. */
  span: [number, number]
}

/** Sex as accepted by the match API. */
export type MatchSex = 'female' | 'male' | 'other'

/** One laboratory value in a match profile. */
export interface LabInput {
  /** Analyte name (`creatinine`). */
  name: string
  /** Measured value. */
  value: number
  /** Unit as entered (`mg/dL`). */
  unit: string
}

/**
 * Body of POST /api/v1/match.
 *
 * Every field is optional: missing information makes criteria unknown, and
 * unknown criteria never exclude a trial. A request must carry either
 * `nct_ids` or at least one non-blank free-text field (`conditions`,
 * `medications`, `notes`); a structured-only profile answers 400. The profile
 * exists in memory for the duration of the request only and is never stored.
 */
export interface MatchRequest {
  /** Age in whole years. */
  age_years?: number
  /** Sex, when provided. */
  sex?: MatchSex
  /** Known conditions, free text. */
  conditions?: string[]
  /** Current and past medications, free text. */
  medications?: string[]
  /**
   * Known biomarker test results, free text exactly as reported (e.g.
   * `EGFR T790M`, `HER2-positive`). Blank or absent means not tested /
   * unknown, never negative.
   */
  biomarkers?: string[]
  /** A few laboratory values. */
  labs?: LabInput[]
  /** ECOG performance status (0-4). */
  performance_status?: number
  /** Pregnancy status. */
  pregnant?: boolean
  /** Free-text notes: search text and the source of the extracted fields. */
  notes?: string
  /**
   * Trials to evaluate instead of searching. Required when the request has no
   * free text; when present it is the candidate set.
   */
  nct_ids?: string[]
  /** Results per group. The server defaults to 50 and caps at 200. */
  k?: number
}

/** Kind of one extracted profile field. */
export type ExtractedFieldKind =
  | 'age'
  | 'sex'
  | 'condition'
  | 'medication'
  | 'lab'
  | 'performance_status'
  | 'pregnant'

/** One field the server recognised in the free-text notes. */
export interface ExtractedField {
  /** Which profile field was recognised. */
  field: ExtractedFieldKind
  /** Human-readable value (`45`, `female`, `creatinine 1.2 mg/dL`). */
  value: string
  /** Half-open byte span `[start, end)` of the source text in the notes. */
  span: [number, number]
  /** Extractor confidence, 0 to 1. */
  confidence: number
}

/** Response of POST /api/v1/profile/extract. */
export interface ExtractResponse {
  /** Fields recognised in the notes, ordered by source span. */
  extracted: ExtractedField[]
  /** Safety statement. */
  safety: string
}

/** Verdict of one matched trial. */
export type MatchVerdict =
  | 'likely_eligible'
  | 'possibly_eligible'
  | 'likely_ineligible'

/**
 * One criterion's structured explanation in a match result.
 *
 * `line` is the rendered one-line evaluation (kept from earlier versions);
 * `text` and `kind` carry the original criterion text and its kind.
 */
export interface MatchExplanation {
  /** Rendered one-line explanation. */
  line: string
  /** Original criterion text from the rule set. */
  text: string
  /** Criterion kind, on-disk spelling (`age`, `lab_value`, ...). */
  kind: string
}

/** One grouped match result. */
export interface MatchEntry {
  /** ClinicalTrials.gov identifier. */
  nct_id: string
  /** Brief registry title. */
  title: string
  /** Group this entry was sorted into. */
  verdict: MatchVerdict
  /** Criteria that could not be decided from the profile. */
  unknown_count: number
  /** Criteria that counted against the trial. */
  violated_count: number
  /** One structured explanation per criterion, in rule-set order. */
  explanation: MatchExplanation[]
  /** Safety statement. */
  safety: string
  /** Structured summary for the card; absent on older servers. */
  brief?: ResultBrief | null
}

/** Grouped response of POST /api/v1/match. */
export interface MatchResponse {
  /** No criterion counted against the trial and few are unknown. */
  likely_eligible: MatchEntry[]
  /** No criterion counted against the trial but many are unknown. */
  possibly_eligible: MatchEntry[]
  /** At least one criterion counted against the trial. */
  likely_ineligible: MatchEntry[]
  /** Fields recognised in the notes, with source span and confidence. */
  extracted: ExtractedField[]
  /** The only affirmative sentence the API may produce. */
  wording: string
  /** Safety statement. */
  safety: string
  /** Wall-clock time spent on the request. */
  took_ms: number
}

/** Error raised for non-2xx API responses. */
export class ApiError extends Error {
  /** HTTP status code. */
  readonly status: number

  constructor(message: string, status: number) {
    super(message)
    this.name = 'ApiError'
    this.status = status
  }
}

/** True when `error` is the abort error of a cancelled request. */
export function isAbortError(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    (error as { name: unknown }).name === 'AbortError'
  )
}

async function readError(response: Response): Promise<never> {
  let message = `Request failed with status ${response.status}`
  try {
    const body = (await response.json()) as Partial<ErrorResponse>
    if (body.error) message = body.error
  } catch {
    // Keep the status-based message when the body is not JSON.
  }
  throw new ApiError(message, response.status)
}

async function getJson<T>(path: string, signal?: AbortSignal): Promise<T> {
  const response = await fetch(`${API_BASE}${path}`, {
    headers: { Accept: 'application/json' },
    signal,
  })
  if (!response.ok) return readError(response)
  return (await response.json()) as T
}

async function postJson<T>(
  path: string,
  body: unknown,
  signal?: AbortSignal,
): Promise<T> {
  const response = await fetch(`${API_BASE}${path}`, {
    method: 'POST',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  })
  if (!response.ok) return readError(response)
  return (await response.json()) as T
}

/** Attribute filters of a search request, sent beside `q` and `k`. */
export interface SearchAttributeFilters {
  /** Age in whole years (`age_years`). */
  ageYears?: number
  /** `female`, `male` or `other` (`sex`). */
  sex?: string
}

/** Order of the returned search result pool. */
export type SearchSort = 'relevance' | 'start_date' | 'enrollment' | 'distance'

/** Response format of the search endpoint. */
export type SearchFormat = 'json' | 'csv' | 'trec'

/**
 * Optional switches of a search request.
 *
 * Omitted fields keep the server defaults; toggles are sent as `on`/`off`,
 * the spelling the endpoint accepts.
 */
export interface SearchRequestOptions {
  /** Rescore the top candidates with the reranker (400 when none is loaded). */
  rerank?: boolean
  /** Concept expansion for this request, overriding the process default. */
  expand?: boolean
  /** Order of the returned pool (server default: relevance). */
  sort?: SearchSort
  /** Response format (an explicit format lifts the server's `k` cap). */
  format?: SearchFormat
  /** Reference latitude (-90..90); sent only together with `lon`. */
  lat?: number
  /** Reference longitude (-180..180); sent only together with `lat`. */
  lon?: number
  /** Keep only trials with a geo-complete site within this many km. */
  radiusKm?: number
}

/**
 * Query parameters of `GET /api/v1/search`: the text query, page size,
 * attribute filters and ranking/export switches.
 */
export function searchQueryParams(
  query: string,
  k = 10,
  filters: SearchAttributeFilters = {},
  options: SearchRequestOptions = {},
): URLSearchParams {
  const params = new URLSearchParams({ q: query, k: String(k) })
  if (filters.ageYears !== undefined) {
    params.set('age_years', String(filters.ageYears))
  }
  if (filters.sex !== undefined) {
    params.set('sex', filters.sex)
  }
  if (options.rerank !== undefined) {
    params.set('rerank', options.rerank ? 'on' : 'off')
  }
  if (options.expand !== undefined) {
    params.set('expand', options.expand ? 'on' : 'off')
  }
  if (options.sort !== undefined) params.set('sort', options.sort)
  if (options.format !== undefined) params.set('format', options.format)
  // The endpoint takes the reference point as a pair, and `radius_km` only
  // with it; a half-given point is omitted rather than sent to a 400.
  if (options.lat !== undefined && options.lon !== undefined) {
    params.set('lat', String(options.lat))
    params.set('lon', String(options.lon))
    if (options.radiusKm !== undefined) {
      params.set('radius_km', String(options.radiusKm))
    }
  }
  return params
}

/** Absolute URL of a search request, for downloads outside the JSON client. */
export function searchUrl(
  query: string,
  k = 10,
  filters: SearchAttributeFilters = {},
  options: SearchRequestOptions = {},
): string {
  return `${API_BASE}/api/v1/search?${searchQueryParams(query, k, filters, options).toString()}`
}

/**
 * Absolute URL of the FHIR R4 `ResearchStudy` export of one trial, for a
 * plain link/download outside the JSON client.
 */
export function trialFhirUrl(nctId: string): string {
  return `${API_BASE}/api/v1/trial/${encodeURIComponent(nctId)}/fhir`
}

/** Searches trials. `k` is capped at 100 by the server. */
export function searchTrials(
  query: string,
  k = 10,
  filters: SearchAttributeFilters = {},
  signal?: AbortSignal,
  options: SearchRequestOptions = {},
): Promise<SearchResponse> {
  const params = searchQueryParams(query, k, filters, options)
  return getJson<SearchResponse>(`/api/v1/search?${params.toString()}`, signal)
}

/**
 * Fetches the results of a search in the requested export format.
 *
 * The caller saves the blob under a file name of its choice, so the server
 * does not need to set a Content-Disposition header.
 */
export async function fetchSearchExport(
  query: string,
  k: number,
  filters: SearchAttributeFilters,
  options: SearchRequestOptions & { format: SearchFormat },
  signal?: AbortSignal,
): Promise<Blob> {
  const response = await fetch(searchUrl(query, k, filters, options), { signal })
  if (!response.ok) return readError(response)
  return response.blob()
}

/** Fetches the full record of one trial. */
export function getTrial(
  nctId: string,
  signal?: AbortSignal,
): Promise<TrialRecord> {
  return getJson<TrialRecord>(
    `/api/v1/trial/${encodeURIComponent(nctId)}`,
    signal,
  )
}

/** Fetches index statistics. */
export function getStats(signal?: AbortSignal): Promise<StatsResponse> {
  return getJson<StatsResponse>('/api/v1/stats', signal)
}

/**
 * Matches a patient profile against trials.
 *
 * The profile is sent once, processed in memory and never stored. Results are
 * grouped as likely eligible, possibly eligible and likely ineligible, each
 * with criterion-level explanation lines.
 */
export function matchTrials(
  request: MatchRequest,
  signal?: AbortSignal,
): Promise<MatchResponse> {
  return postJson<MatchResponse>('/api/v1/match', request, signal)
}

/**
 * Extracts structured profile fields from free-text notes.
 *
 * The extractor runs on the server so the concept dictionary and the pattern
 * rules have a single implementation; the client only displays and edits the
 * result. The notes are processed in memory and never stored.
 */
export function extractProfile(
  notes: string,
  signal?: AbortSignal,
): Promise<ExtractResponse> {
  return postJson<ExtractResponse>('/api/v1/profile/extract', { notes }, signal)
}

/** One prefix completion returned by GET /api/v1/suggest. */
export interface Suggestion {
  /** Completed term, lowercase. */
  term: string
  /** Dictionary the term came from. */
  source: 'concept' | 'index'
  /** Document frequency used for ranking. */
  doc_freq: number
}

/** Body of GET /api/v1/suggest. */
export interface SuggestResponse {
  suggestions: Suggestion[]
  /** Wall-clock time spent on the request. */
  took_ms: number
  /** Safety statement. */
  safety: string
}

/**
 * Fetches prefix completions for `q`.
 *
 * The endpoint needs at least two characters and clamps `limit` to 1..=20;
 * a shorter prefix simply returns an empty list.
 */
export function suggestTerms(
  q: string,
  limit = 8,
  signal?: AbortSignal,
): Promise<SuggestResponse> {
  const params = new URLSearchParams({ q, limit: String(limit) })
  return getJson<SuggestResponse>(
    `/api/v1/suggest?${params.toString()}`,
    signal,
  )
}
