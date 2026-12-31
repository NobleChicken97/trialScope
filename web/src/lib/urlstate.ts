/**
 * State <-> URL fragment serialization for the search and match pages.
 *
 * Pages have clean paths, and shareable page state lives in the fragment so
 * it is never sent to CloudFront, S3 or the API logs:
 *
 * - search: `/search#q=diabetes&status=RECRUITING&phase=PHASE3&country=India&age_years=40&sex=female&k=10&rerank=1&expand=1&sort=start_date&geo=51.05,3.71667,25&c=NCT01234567,NCT02345678`
 * - match:  `/match#p={"a":45,"s":"female","c":["breast cancer"]}` (compact JSON)
 *
 * The pre-clean-URL shapes (`#/search?q=...`, `#/match?p=...`) are still
 * parsed; the router migrates them to the clean path with the same fragment.
 * Parsing is defensive: unknown parameters, malformed JSON and values of the
 * wrong shape are dropped, and absent fields fall back to the page defaults.
 */
import type { MatchRequest, MatchSex, SearchSort } from '../api'
import type { FilterValues } from './filters'
import {
  MAX_AGE_YEARS,
  MIN_AGE_YEARS,
  PHASE_OPTIONS,
  SEX_OPTIONS,
  STATUS_OPTIONS,
} from './filters'

/** Delay before a page state change is written back to the URL. */
export const URL_WRITE_DELAY_MS = 250

/** Longest notes text carried in a match link. */
export const NOTES_URL_LIMIT = 1000

/** Search results per page when the URL does not say otherwise. */
export const DEFAULT_SEARCH_K = 10

/** Longest free-text search query accepted from a link (the input cap). */
const QUERY_LIMIT = 512

/** Longest condition / medication / country entry accepted from a link. */
const ENTRY_LIMIT = 500

/** Most trials a comparison can hold (`c` in the fragment). */
export const MAX_COMPARE_IDS = 3

/** Largest proximity radius the search endpoint accepts, in kilometres. */
export const MAX_GEO_RADIUS_KM = 20000

/**
 * Proximity search point carried by `geo=lat,lon[,radius_km]`: a reference
 * pair plus an optional radius. Both coordinates must be present and in
 * range; the radius is optional and must be positive.
 */
export interface GeoSearchValues {
  /** Reference latitude, -90..90. */
  lat: number
  /** Reference longitude, -180..180. */
  lon: number
  /** Radius in kilometres (0 < radius <= `MAX_GEO_RADIUS_KM`), when set. */
  radiusKm?: number
}

/** Search page state carried in the URL. */
export interface SearchUrlState {
  query: string
  filters: FilterValues
  /** NCT ids selected for comparison (`c`), at most `MAX_COMPARE_IDS`. */
  compare: string[]
  /** Results per page (`k`). */
  k: number
  /** Ranking toggle, kept for links produced by newer builds. */
  rerank: boolean
  /** Query expansion toggle, kept for links produced by newer builds. */
  expand: boolean
  /** Order of the returned result pool (`relevance` when absent). */
  sort: SearchSort
  /** Proximity point (`geo`); absent means no geo filtering or distances. */
  geo?: GeoSearchValues
}

/** Match page state carried in the URL. */
export interface MatchUrlState {
  profile: MatchRequest
  /** Whether notes are part of the link (explicit opt-in). */
  includeNotes: boolean
}

/** Compact wire shape of a match profile; short keys keep links small. */
interface CompactMatchProfile {
  /** age_years */
  a?: number
  /** sex */
  s?: MatchSex
  /** conditions */
  c?: string[]
  /** medications */
  m?: string[]
  /** biomarkers */
  b?: string[]
  /** labs: name, value, unit */
  l?: Array<{ n: string; v: number; u: string }>
  /** performance_status */
  ps?: number
  /** pregnant */
  pr?: boolean
  /** notes (only when explicitly shared) */
  n?: string
}

/** Path used when a route carries page state in its fragment. */
const STATE_PATHS: Record<'search' | 'match' | 'about', string> = {
  search: '/search',
  match: '/match',
  about: '/about',
}

/** Canonical path used when a route carries no state. */
const EMPTY_PATHS: Record<'search' | 'match' | 'about', string> = {
  search: '/',
  match: '/match',
  about: '/about',
}

/**
 * Query parameters of a URL fragment.
 *
 * Accepts the current `#q=x&...` shape and the legacy `#/search?q=x&...`
 * shape; a bare legacy route (`#/match`) carries no state and yields an
 * empty set.
 */
export function hashParams(hash: string): URLSearchParams {
  const question = hash.indexOf('?')
  if (question !== -1) return new URLSearchParams(hash.slice(question + 1))
  const raw = hash.replace(/^#/, '')
  if (raw === '' || raw.startsWith('/')) return new URLSearchParams()
  return new URLSearchParams(raw)
}

/**
 * Replaces the current history entry with the clean route path and its
 * state fragment (`/search#q=...`); an empty state keeps the canonical path
 * (`/` for search, `/match`, `/about`).
 *
 * `replaceState` does not fire `hashchange` or `popstate`, so the page that
 * wrote the URL is not notified about its own write and the route does not
 * remount.
 */
export function writeHashParams(
  route: 'search' | 'match' | 'about',
  params: URLSearchParams,
): void {
  const query = params.toString()
  const target =
    query === '' ? EMPTY_PATHS[route] : `${STATE_PATHS[route]}#${query}`
  window.history.replaceState(null, '', target)
}

/** Keeps only values the corresponding control could have produced. */
function knownValue(
  value: string | null,
  options: ReadonlyArray<{ value: string }>,
): string {
  if (value === null) return ''
  return options.some((option) => option.value === value) ? value : ''
}

/** Parses a whole number inside `[min, max]`; anything else is `undefined`. */
function integerInRange(
  value: string | null,
  min: number,
  max: number,
): number | undefined {
  if (value === null || value.trim() === '') return undefined
  const number = Number(value)
  if (!Number.isInteger(number) || number < min || number > max) {
    return undefined
  }
  return number
}

/** Parses an on/off flag (`1` or `true`); anything else is off. */
function flag(value: string | null): boolean {
  return value === '1' || value === 'true'
}

/** Parses the result order; unknown values fall back to relevance. */
function sortParam(value: string | null): SearchSort {
  return value === 'start_date' || value === 'enrollment' || value === 'distance'
    ? value
    : 'relevance'
}

/** A finite number parsed from text; anything else is `undefined`. */
function finiteNumber(value: string): number | undefined {
  const text = value.trim()
  if (text === '') return undefined
  const number = Number(text)
  return Number.isFinite(number) ? number : undefined
}

/** A finite radius inside `(0, MAX_GEO_RADIUS_KM]`; anything else drops it. */
function radiusValue(value: number | undefined): number | undefined {
  return value !== undefined && value > 0 && value <= MAX_GEO_RADIUS_KM
    ? value
    : undefined
}

/**
 * The given geo point when its latitude/longitude pair is complete and in
 * range, with an out-of-range radius dropped; otherwise `undefined`.
 */
export function normalizeGeoValues(
  geo: GeoSearchValues | undefined | null,
): GeoSearchValues | undefined {
  if (geo === undefined || geo === null) return undefined
  const { lat, lon } = geo
  if (!Number.isFinite(lat) || lat < -90 || lat > 90) return undefined
  if (!Number.isFinite(lon) || lon < -180 || lon > 180) return undefined
  const radiusKm = radiusValue(geo.radiusKm)
  return radiusKm === undefined ? { lat, lon } : { lat, lon, radiusKm }
}

/**
 * Parses typed latitude/longitude/radius text into a geo point. Both
 * coordinates are required and must be in range, and a typed radius must be
 * valid, or the whole point is `undefined` (so a half-typed point never
 * reaches the endpoint, which takes the pair together).
 */
export function parseGeoValues(
  latText: string,
  lonText: string,
  radiusText: string,
): GeoSearchValues | undefined {
  const lat = finiteNumber(latText)
  const lon = finiteNumber(lonText)
  if (lat === undefined || lon === undefined) return undefined
  if (radiusText.trim() !== '') {
    // A typed radius must be valid (unlike a URL radius, which only drops).
    if (radiusValue(finiteNumber(radiusText)) === undefined) return undefined
  }
  return normalizeGeoValues({
    lat,
    lon,
    radiusKm: finiteNumber(radiusText),
  })
}

/** Parses the `geo` parameter (`lat,lon[,radius_km]`), defensively. */
function geoParam(value: string | null): GeoSearchValues | undefined {
  if (value === null || value.trim() === '') return undefined
  const parts = value.split(',')
  if (parts.length < 2 || parts.length > 3) return undefined
  const lat = finiteNumber(parts[0] ?? '')
  const lon = finiteNumber(parts[1] ?? '')
  if (lat === undefined || lon === undefined) return undefined
  // An invalid radius drops only the radius; the pair still applies.
  return normalizeGeoValues({ lat, lon, radiusKm: finiteNumber(parts[2] ?? '') })
}

/** The chip label for an active proximity point, e.g. `Near 51.05, 3.71667 ± 25 km`. */
export function formatGeoLabel(geo: GeoSearchValues): string {
  const radius =
    geo.radiusKm === undefined ? '' : ` ± ${String(geo.radiusKm)} km`
  return `Near ${String(geo.lat)}, ${String(geo.lon)}${radius}`
}

/** The age filter as typed, or empty when it is not a valid age. */
function ageParam(value: string | null): string {
  const age = integerInRange(value, MIN_AGE_YEARS, MAX_AGE_YEARS)
  return age === undefined ? '' : String(age)
}

/** A registry id as the compare selection carries it (`NCT` plus 8 digits). */
const NCT_ID_PATTERN = /^NCT\d{8}$/

/**
 * Valid compare ids from any source: exact NCT shape only, duplicates
 * dropped (first occurrence wins), capped at `MAX_COMPARE_IDS`.
 */
export function normalizeCompareIds(ids: Iterable<string>): string[] {
  const seen = new Set<string>()
  const normalized: string[] = []
  for (const id of ids) {
    const candidate = id.trim()
    if (!NCT_ID_PATTERN.test(candidate) || seen.has(candidate)) continue
    seen.add(candidate)
    normalized.push(candidate)
    if (normalized.length >= MAX_COMPARE_IDS) break
  }
  return normalized
}

/** Parses the `c` parameter: comma-joined NCT ids, defensively. */
function compareParam(value: string | null): string[] {
  if (value === null || value === '') return []
  return normalizeCompareIds(value.split(','))
}

/** Serializes search state into hash query parameters, omitting defaults. */
export function searchStateToParams(state: SearchUrlState): URLSearchParams {
  const params = new URLSearchParams()
  const query = state.query.trim()
  if (query !== '') params.set('q', query)
  if (state.filters.status !== '') params.set('status', state.filters.status)
  if (state.filters.phase !== '') params.set('phase', state.filters.phase)
  if (state.filters.country !== '') params.set('country', state.filters.country)
  if (state.filters.age !== '') params.set('age_years', state.filters.age)
  if (state.filters.sex !== '') params.set('sex', state.filters.sex)
  if (state.k !== DEFAULT_SEARCH_K) params.set('k', String(state.k))
  if (state.rerank) params.set('rerank', '1')
  if (state.expand) params.set('expand', '1')
  const geo = normalizeGeoValues(state.geo)
  // Ordering by distance needs a reference point; without one it is relevance.
  const sort = state.sort === 'distance' && geo === undefined ? 'relevance' : state.sort
  if (sort !== 'relevance') params.set('sort', sort)
  if (geo !== undefined) {
    const parts = [String(geo.lat), String(geo.lon)]
    if (geo.radiusKm !== undefined) parts.push(String(geo.radiusKm))
    params.set('geo', parts.join(','))
  }
  const compare = normalizeCompareIds(state.compare ?? [])
  if (compare.length > 0) params.set('c', compare.join(','))
  return params
}

/** Parses search state from hash query parameters, ignoring invalid values. */
export function searchStateFromParams(params: URLSearchParams): SearchUrlState {
  const geo = geoParam(params.get('geo'))
  const sort = sortParam(params.get('sort'))
  return {
    query: (params.get('q') ?? '').slice(0, QUERY_LIMIT),
    filters: {
      status: knownValue(params.get('status'), STATUS_OPTIONS),
      phase: knownValue(params.get('phase'), PHASE_OPTIONS),
      country: (params.get('country') ?? '').trim().slice(0, ENTRY_LIMIT),
      age: ageParam(params.get('age_years')),
      sex: knownValue(params.get('sex'), SEX_OPTIONS),
    },
    compare: compareParam(params.get('c')),
    k: integerInRange(params.get('k'), 1, 100) ?? DEFAULT_SEARCH_K,
    rerank: flag(params.get('rerank')),
    expand: flag(params.get('expand')),
    // `sort=distance` without a valid point cannot be honoured.
    sort: sort === 'distance' && geo === undefined ? 'relevance' : sort,
    geo,
  }
}

/** True for a plain JSON object. */
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

/** Trimmed, capped, non-empty strings of a JSON array; `undefined` if none. */
function stringList(value: unknown): string[] | undefined {
  if (!Array.isArray(value)) return undefined
  const items = value
    .filter((item): item is string => typeof item === 'string')
    .map((item) => item.trim().slice(0, ENTRY_LIMIT))
    .filter((item) => item !== '')
  return items.length > 0 ? items : undefined
}

/** Valid lab rows of a JSON array; `undefined` if none. */
function labList(value: unknown): MatchRequest['labs'] {
  if (!Array.isArray(value)) return undefined
  const labs: NonNullable<MatchRequest['labs']> = []
  for (const item of value) {
    if (!isRecord(item)) continue
    const name = typeof item.n === 'string' ? item.n.trim().slice(0, 80) : ''
    const unit = typeof item.u === 'string' ? item.u.trim().slice(0, 20) : ''
    const number = typeof item.v === 'number' ? item.v : Number.NaN
    if (name === '' || !Number.isFinite(number)) continue
    labs.push({ name, value: number, unit })
  }
  return labs.length > 0 ? labs : undefined
}

/** Projects a profile onto the compact wire shape. */
function compactMatchProfile(
  profile: MatchRequest,
  includeNotes: boolean,
): CompactMatchProfile {
  const compact: CompactMatchProfile = {}
  if (profile.age_years !== undefined) compact.a = profile.age_years
  if (profile.sex !== undefined) compact.s = profile.sex
  if (profile.conditions !== undefined && profile.conditions.length > 0) {
    compact.c = profile.conditions
  }
  if (profile.medications !== undefined && profile.medications.length > 0) {
    compact.m = profile.medications
  }
  if (profile.biomarkers !== undefined && profile.biomarkers.length > 0) {
    compact.b = profile.biomarkers
  }
  if (profile.labs !== undefined && profile.labs.length > 0) {
    compact.l = profile.labs.map((lab) => ({
      n: lab.name,
      v: lab.value,
      u: lab.unit,
    }))
  }
  if (profile.performance_status !== undefined) {
    compact.ps = profile.performance_status
  }
  if (profile.pregnant !== undefined) compact.pr = profile.pregnant
  const notes = profile.notes?.trim() ?? ''
  if (includeNotes && notes !== '') compact.n = notes.slice(0, NOTES_URL_LIMIT)
  return compact
}

/**
 * Serializes match state into hash query parameters.
 *
 * Notes are only written when `includeNotes` is set: a link is shareable by
 * nature, so free-text notes need an explicit opt-in.
 */
export function matchStateToParams(state: MatchUrlState): URLSearchParams {
  const params = new URLSearchParams()
  const compact = compactMatchProfile(state.profile, state.includeNotes)
  if (Object.keys(compact).length > 0) params.set('p', JSON.stringify(compact))
  return params
}

/** Parses match state from hash query parameters, ignoring invalid values. */
export function matchStateFromParams(params: URLSearchParams): MatchUrlState {
  const raw = params.get('p')
  if (raw === null) return { profile: {}, includeNotes: false }

  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return { profile: {}, includeNotes: false }
  }
  if (!isRecord(parsed)) return { profile: {}, includeNotes: false }

  const profile: MatchRequest = {}

  const age = typeof parsed.a === 'number' ? parsed.a : Number.NaN
  if (Number.isInteger(age) && age >= MIN_AGE_YEARS && age <= MAX_AGE_YEARS) {
    profile.age_years = age
  }
  if (parsed.s === 'female' || parsed.s === 'male' || parsed.s === 'other') {
    profile.sex = parsed.s
  }
  const conditions = stringList(parsed.c)
  if (conditions !== undefined) profile.conditions = conditions
  const medications = stringList(parsed.m)
  if (medications !== undefined) profile.medications = medications
  const biomarkers = stringList(parsed.b)
  if (biomarkers !== undefined) profile.biomarkers = biomarkers
  const labs = labList(parsed.l)
  if (labs !== undefined) profile.labs = labs
  const performance = typeof parsed.ps === 'number' ? parsed.ps : Number.NaN
  if (Number.isInteger(performance) && performance >= 0 && performance <= 4) {
    profile.performance_status = performance
  }  if (typeof parsed.pr === 'boolean') profile.pregnant = parsed.pr

  const notes =
    typeof parsed.n === 'string'
      ? parsed.n.trim().slice(0, NOTES_URL_LIMIT)
      : ''
  const includeNotes = notes !== ''
  if (includeNotes) profile.notes = notes

  return { profile, includeNotes }
}
