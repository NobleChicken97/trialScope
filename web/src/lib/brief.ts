/**
 * Presentation helpers for the structured trial brief.
 *
 * The brief is a server-built summary carried beside a search hit or match
 * entry (`ResultBrief`) and, on the trial sheet, derived from the stored
 * record. Everything here is a deterministic template: dates, counts and
 * labels are formatted, never paraphrased, and no helper produces medical
 * advice or a claim the record does not support.
 */

import { createElement } from 'react'
import type { ReactNode } from 'react'
import type {
  Explanation,
  ResultBrief,
  TrialRecord,
} from '../api'
import { formatPhase, formatStatus } from './format'

/** Deterministic month names; `Intl` would move with the reader's locale. */
const MONTHS = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
]

/** Precision of a formatted registry date. */
export type DateStyle = 'month' | 'day'

/** What every brief-aware helper needs: the object and its optional brief. */
export interface Briefed {
  brief?: ResultBrief | null
}

/** One fact on a result card's strip. */
export interface FactItem {
  label: string
  value: string
}

/** Eligibility overview shown on the result card. */
export interface EligibilitySummary {
  /** Parsed criteria, inclusion plus exclusion. */
  total: number
  inclusion: number
  exclusion: number
  /** Criteria the parser was unsure about. */
  lowConfidence: number
  /** Human age range. */
  age: string
  /** Human sex label. */
  sex: string
}

/** One outcome row of the trial sheet. */
export interface OutcomeItem {
  kind: 'primary' | 'secondary'
  measure: string
  timeFrame: string | null
  description: string | null
}

/** Confidence below which a parsed criterion counts as low confidence.
 *  Matches the server's `LOW_CONFIDENCE_THRESHOLD` (0.5), so the trial sheet
 *  and the search/match cards report the same count. */
export const LOW_CONFIDENCE_BELOW = 0.5

/** Public ClinicalTrials.gov record URL for an NCT id. */
export function registryUrl(nctId: string): string {
  return `https://clinicaltrials.gov/study/${encodeURIComponent(nctId)}`
}

/** PubMed record URL for a PMID. Callers validate the PMID is digits only. */
export function pubmedUrl(pmid: string): string {
  return `https://pubmed.ncbi.nlm.nih.gov/${encodeURIComponent(pmid)}/`
}

/** Europe PMC record URL for a PMID. Callers validate the PMID is digits only. */
export function europePmcUrl(pmid: string): string {
  return `https://europepmc.org/article/MED/${encodeURIComponent(pmid)}`
}

/** PubMed search URL for an NCT id, used when no publication is linked. */
export function pubmedSearchUrl(nctId: string): string {
  return `https://pubmed.ncbi.nlm.nih.gov/?term=${encodeURIComponent(nctId)}`
}

/** Europe PMC search URL for an NCT id, used when no publication is linked. */
export function europePmcSearchUrl(nctId: string): string {
  return `https://europepmc.org/search?query=${encodeURIComponent(nctId)}`
}

/** Capitalizes the first letter of a free-form registry value. */
function humanize(value: string): string {
  const words = value.trim().replace(/[_-]+/g, ' ').toLowerCase()
  if (words === '') return ''
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** Whole years from an age stored in days, or `null` when unusable. */
function wholeYears(days: number | null | undefined): number | null {
  if (days === null || days === undefined || !Number.isFinite(days)) {
    return null
  }
  return Math.max(0, Math.round(days / 365.25))
}

/**
 * Formats an ISO registry date at month or day precision.
 *
 * `YYYY` -> `2019`, `YYYY-MM` -> `Aug 2019`, `YYYY-MM-DD` -> `26 Aug 2019`.
 * A coarser value keeps its precision at either style. Missing values read
 * `Not reported`; anything that is not a valid ISO date is returned as sent,
 * so a malformed registry value stays visible instead of becoming a guess.
 */
export function formatDate(
  value: string | null | undefined,
  style: DateStyle,
): string {
  if (value === null || value === undefined) return 'Not reported'
  const raw = value.trim()
  if (raw === '') return 'Not reported'

  const match = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec(raw)
  if (!match) return raw

  const year = Number(match[1])
  const month = match[2] === undefined ? null : Number(match[2])
  const day = match[3] === undefined ? null : Number(match[3])

  if (month !== null && (month < 1 || month > 12)) return raw
  if (day !== null) {
    if (month === null || day < 1 || day > 31) return raw
    // Reject dates the calendar does not have (`2019-02-31`).
    const probe = new Date(Date.UTC(year, month - 1, day))
    if (
      probe.getUTCFullYear() !== year ||
      probe.getUTCMonth() !== month - 1 ||
      probe.getUTCDate() !== day
    ) {
      return raw
    }
  }

  if (month === null) return String(year)
  const monthName = MONTHS[month - 1]
  if (style === 'day' && day !== null) return `${day} ${monthName} ${year}`
  return `${monthName} ${year}`
}

/** Formats an enrollment count with comma grouping (`1,234`). */
export function formatEnrollment(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return 'Not reported'
  }
  return String(Math.trunc(value)).replace(/\B(?=(\d{3})+(?!\d))/g, ',')
}

/** Human label of a registry study type. */
export function formatStudyType(
  value: string | null | undefined,
): string {
  const key = (value ?? '').trim().toUpperCase()
  switch (key) {
    case 'INTERVENTIONAL':
      return 'Interventional'
    case 'OBSERVATIONAL':
      return 'Observational'
    case 'EXPANDED_ACCESS':
      return 'Expanded access'
    case '':
      return 'Not reported'
    default:
      return humanize(key)
  }
}

/** Human sex label for the values the registry uses. */
export function formatSex(value: string | null | undefined): string {
  const key = (value ?? '').trim().toUpperCase()
  switch (key) {
    case 'ALL':
      return 'All sexes'
    case 'FEMALE':
      return 'Female'
    case 'MALE':
      return 'Male'
    case '':
      return 'Not reported'
    default:
      return humanize(key)
  }
}

/**
 * Formats a registry age window as whole years: `18+`, `18–65`, `Up to 65`.
 *
 * The display uses an en dash but the string stays plain text so it can be
 * copied and read without font tricks.
 */
export function formatAgeRange(
  minDays: number | null | undefined,
  maxDays: number | null | undefined,
): string {
  const min = wholeYears(minDays)
  const max = wholeYears(maxDays)
  if (min === null && max === null) return 'Not reported'
  if (min !== null && max !== null) {
    return min === max ? `${min}` : `${min}–${max}`
  }
  if (min !== null) return `${min}+`
  if (max !== null) return `Up to ${max}`
  return 'Not reported'
}

/** True when the brief carries any usable value. */
function briefIsEmpty(brief: ResultBrief): boolean {
  return (
    brief.status === null &&
    brief.phase === null &&
    brief.study_type === null &&
    brief.start_date === null &&
    brief.completion_date === null &&
    brief.last_update_date === null &&
    brief.enrollment === null &&
    brief.countries.length === 0 &&
    brief.conditions.length === 0 &&
    brief.interventions.length === 0 &&
    brief.summary === null
  )
}

/** Four facts for the result card: dates, enrollment and location. */
export function factItems(result: Briefed): FactItem[] {
  const brief = result.brief
  if (!brief || briefIsEmpty(brief)) return []
  const countries = brief.countries.filter((name) => name.trim() !== '')

  const hasCompletion = Boolean(brief.completion_date)
  const hasUpdate = Boolean(brief.last_update_date)
  const completion = hasCompletion
    ? formatDate(brief.completion_date, 'month')
    : hasUpdate
      ? formatDate(brief.last_update_date, 'month')
      : 'Not reported'

  let location = 'Not reported'
  if (countries.length === 1) location = countries[0]
  else if (countries.length > 1) {
    location = `${countries.length} countries`
  }

  return [
    { label: 'Started', value: formatDate(brief.start_date, 'month') },
    {
      label: hasCompletion ? 'Completed' : hasUpdate ? 'Last update' : 'Completed',
      value: completion,
    },
    { label: 'Enrollment', value: formatEnrollment(brief.enrollment) },
    { label: 'Location', value: location },
  ]
}

/** Shortens a long condition phrase at a word boundary. */
function clampText(text: string, limit: number): string {
  if (text.length <= limit) return text
  const cut = text.slice(0, limit)
  const space = cut.lastIndexOf(' ')
  return `${(space > limit * 0.6 ? cut.slice(0, space) : cut).trimEnd()}…`
}

/** Joins up to two condition names into a `for ...` phrase. */
function conditionPhrase(conditions: string[], limit: number): string {
  const named = conditions.map((name) => name.trim()).filter(Boolean)
  if (named.length === 0) return ''
  if (named.length === 1) return ` for ${clampText(named[0], limit)}`
  return ` for ${clampText(named[0], limit)} and ${clampText(named[1], limit)}`
}

/** Joins the second sentence's clauses, ending with one period. */
function detailSentence(clauses: string[]): string {
  const kept = clauses.filter((clause) => clause !== '')
  if (kept.length === 0) return ''
  return `${kept.join('; ')}.`
}

/**
 * One template sentence describing a trial, under about 220 characters.
 *
 * Example: `A completed interventional trial for type 2 diabetes. 24
 * participants; ran August 2019 to July 2021; United States.` Enrollment is
 * reported as the record states it, never as "planned" or "actual", because
 * the record does not distinguish the two. Missing clauses are omitted
 * cleanly, and a very long condition list falls back to fewer clauses before
 * any hard cut.
 */
export function briefSentence(result: Briefed): string {
  const brief = result.brief
  if (!brief || briefIsEmpty(brief)) return ''

  const status =
    brief.status && brief.status.trim().toUpperCase() !== 'UNKNOWN'
      ? formatStatus(brief.status).toLowerCase()
      : ''
  const phase =
    brief.phase && brief.phase.trim().toUpperCase() !== 'NA'
      ? formatPhase(brief.phase).toLowerCase()
      : ''
  const studyType =
    brief.study_type && formatStudyType(brief.study_type) !== 'Not reported'
      ? formatStudyType(brief.study_type).toLowerCase()
      : ''

  const adjectives = [status, phase, studyType].filter(Boolean)
  const article = /^[aeiou]/.test(adjectives[0] ?? '') ? 'An' : 'A'
  const subject = `${article} ${adjectives.join(' ')}${adjectives.length > 0 ? ' ' : ''}trial`

  const clauses: string[] = []
  if (brief.enrollment !== null) {
    clauses.push(`${formatEnrollment(brief.enrollment)} participants`)
  }
  const hasStart = Boolean(brief.start_date)
  const hasCompletion = Boolean(brief.completion_date)
  if (hasStart && hasCompletion) {
    clauses.push(
      `ran ${formatDate(brief.start_date, 'month')} to ${formatDate(brief.completion_date, 'month')}`,
    )
  } else if (hasStart) {
    clauses.push(`started ${formatDate(brief.start_date, 'month')}`)
  } else if (hasCompletion) {
    clauses.push(`completed ${formatDate(brief.completion_date, 'month')}`)
  }
  const countries = brief.countries.filter((name) => name.trim() !== '')
  let countryClause = ''
  if (countries.length === 1) countryClause = countries[0]
  else if (countries.length > 1) countryClause = `${countries.length} countries`

  const build = (conditions: string[], keepCountries: boolean): string => {
    const first = `${subject}${conditionPhrase(conditions, 70)}.`
    const details = detailSentence(
      keepCountries && countryClause !== ''
        ? [...clauses, countryClause]
        : clauses,
    )
    return details === '' ? first : `${first} ${details}`
  }

  const conditions = brief.conditions
  const attempts = [
    build(conditions, true),
    build(conditions.slice(0, 1), true),
    build([], true),
    build([], false),
  ]
  for (const attempt of attempts) {
    if (attempt.length <= 220) return attempt
  }
  return `${attempts[attempts.length - 1].slice(0, 219).trimEnd()}…`
}

/** Parsed-criteria and age/sex overview for a result card. */
export function eligibilitySummary(
  result: Briefed,
): EligibilitySummary | null {
  const brief = result.brief
  if (!brief) return null
  const { inclusion, exclusion, low_confidence: lowConfidence } = brief.criteria
  return {
    total: inclusion + exclusion,
    inclusion,
    exclusion,
    lowConfidence,
    age: formatAgeRange(brief.age_min_days, brief.age_max_days),
    sex: formatSex(brief.sex),
  }
}

/** Escapes a string so it matches literally inside a regular expression. */
function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** Query terms worth highlighting: plain words, two characters or more. */
function highlightTerms(query: string): string[] {
  const seen = new Set<string>()
  const terms: string[] = []
  for (const raw of query.split(/\s+/)) {
    const word = raw.trim().replace(/^["']+|["']+$/g, '')
    if (word === '' || word.length < 2) continue
    // Field filters (`status:RECRUITING`) are query syntax, not text.
    if (word.includes(':')) continue
    const key = word.toLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    terms.push(word)
  }
  return terms.sort((a, b) => b.length - a.length)
}

/**
 * Highlights query terms in `text`, returning React nodes.
 *
 * Matches are wrapped in `<mark>` by React, never by an HTML string, so
 * registry text and a reader's query stay escaped. Punctuation around a
 * match is preserved and matching is case-insensitive.
 */
export function highlightText(
  text: string,
  query?: string | null,
): ReactNode[] {
  if (text === '') return ['']
  const terms = query ? highlightTerms(query) : []
  if (terms.length === 0) return [text]

  const pattern = new RegExp(`(${terms.map(escapeRegExp).join('|')})`, 'gi')
  const parts = text.split(pattern)
  const nodes: ReactNode[] = []
  parts.forEach((part, index) => {
    if (part === '' && index % 2 === 0) return
    if (index % 2 === 1) {
      nodes.push(createElement('mark', { key: `match-${index}` }, part))
    } else {
      nodes.push(part)
    }
  })
  return nodes
}

/** Plain-language labels for the ranking fields, so the card does not leak
 *  index vocabulary (`mesh_conditions`, `official_title`) at the reader. */
const FIELD_LABELS: Record<string, string> = {
  brief_title: 'title',
  title: 'title',
  official_title: 'title',
  summary: 'summary',
  description: 'description',
  conditions: 'conditions',
  interventions: 'interventions',
  mesh_interventions: 'MeSH interventions',
  mesh_conditions: 'MeSH conditions',
  mesh_terms: 'MeSH terms',
  eligibility: 'eligibility text',
  eligibility_text: 'eligibility text',
  keywords: 'keywords',
}

/**
 * The three fields that contributed most to the ranking, in plain language.
 *
 * The card says "Matched in ..." before the snippet; a list of every scored
 * field reads like an engineering dump. Contributions are summed per field,
 * sorted descending, then capped at three. The full table stays behind
 * `Ranking detail`. Ties keep first-seen order.
 */
export function matchedFields(explanation: Explanation): string {
  const scores = new Map<string, number>()
  const firstSeen = new Map<string, number>()
  explanation.terms.forEach((term, index) => {
    if (!term.field) return
    const label =
      FIELD_LABELS[term.field] ?? term.field.replace(/_/g, ' ').toLowerCase()
    if (!firstSeen.has(label)) firstSeen.set(label, index)
    const contribution = Number.isFinite(term.contribution)
      ? Math.max(0, term.contribution)
      : 0
    scores.set(label, (scores.get(label) ?? 0) + contribution)
  })
  const labels = [...scores.keys()]
    .sort((left, right) => {
      const byScore = (scores.get(right) ?? 0) - (scores.get(left) ?? 0)
      if (byScore !== 0) return byScore
      return (firstSeen.get(left) ?? 0) - (firstSeen.get(right) ?? 0)
    })
    .slice(0, 3)
  if (labels.length === 0) return ''
  if (labels.length === 1) return labels[0]
  return `${labels.slice(0, -1).join(', ')} and ${labels[labels.length - 1]}`
}

/** Primary and secondary outcome rows, primary first, record order kept. */
export function outcomeItems(record: TrialRecord): OutcomeItem[] {
  const rows: OutcomeItem[] = []
  for (const outcome of record.outcomes ?? []) {
    const kind = (outcome.kind ?? '').trim().toLowerCase()
    if (kind !== 'primary' && kind !== 'secondary') continue
    const measure = (outcome.measure ?? '').trim()
    const description = (outcome.description ?? '').trim()
    if (measure === '' && description === '') continue
    rows.push({
      kind,
      measure: measure === '' ? 'Untitled outcome' : measure,
      timeFrame:
        outcome.time_frame && outcome.time_frame.trim() !== ''
          ? outcome.time_frame.trim()
          : null,
      description: description === '' ? null : description,
    })
  }
  return [
    ...rows.filter((row) => row.kind === 'primary'),
    ...rows.filter((row) => row.kind === 'secondary'),
  ]
}

/** Builds a brief from a stored trial record, for the trial sheet. */
export function briefFromRecord(record: TrialRecord): ResultBrief {
  const criteria = record.eligible_criteria ?? []
  const outcomes = record.outcomes ?? []
  return {
    status: record.status ?? null,
    phase: record.phase ?? null,
    study_type: record.study_type ?? null,
    start_date: record.start_date ?? null,
    completion_date: record.completion_date ?? null,
    last_update_date: record.last_update_date ?? null,
    enrollment: record.enrollment ?? null,
    countries: record.countries ?? [],
    conditions: record.conditions ?? [],
    interventions: (record.interventions ?? []).flatMap((intervention) => {
      const name = (intervention.name ?? '').trim()
      if (name === '') return []
      return [{ name, type: intervention.type ?? null }]
    }),
    summary: record.summary ?? null,
    criteria: {
      inclusion: criteria.filter(
        (criterion) => criterion.polarity === 'inclusion',
      ).length,
      exclusion: criteria.filter(
        (criterion) => criterion.polarity === 'exclusion',
      ).length,
      low_confidence: criteria.filter(
        (criterion) => criterion.confidence < LOW_CONFIDENCE_BELOW,
      ).length,
    },
    age_min_days: record.min_age ?? null,
    age_max_days: record.max_age ?? null,
    sex: record.sex ?? null,
    healthy_volunteers: record.healthy_volunteers ?? null,
    primary_outcomes: outcomes
      .filter((outcome) => (outcome.kind ?? '').toLowerCase() === 'primary')
      .map((outcome) => (outcome.measure ?? '').trim())
      .filter((measure) => measure !== ''),
  }
}
