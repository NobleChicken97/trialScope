/**
 * Search filter model and query composition.
 *
 * The search endpoint (`GET /api/v1/search`) takes `q`, `k`, `age_years` and
 * `sex`. Status, phase and country travel as field-filter clauses inside `q`
 * (the clauses supported by the engine query language,
 * crates/engine/src/query.rs: `condition:`, `intervention:`, `phase:`,
 * `status:`, `country:` and `title:`; the server turns `status:`, `phase:` and
 * `country:` into metadata post-filters, crates/server/src/search.rs
 * `filter_matches`). Age and sex travel as the separate `age_years` and `sex`
 * request parameters, which the server applies through its attribute filter.
 */

/** Values of the filters the search UI offers. Empty string means "any". */
export interface FilterValues {
  status: string
  phase: string
  country: string
  /** Whole years, as typed; empty means any age. */
  age: string
  /** `female`, `male`, `other`; empty means any sex. */
  sex: string
}

/** No filter selected. */
export const EMPTY_FILTERS: FilterValues = {
  status: '',
  phase: '',
  country: '',
  age: '',
  sex: '',
}

/** One selectable filter value with its display label. */
export interface FilterOption {
  value: string
  label: string
}

/**
 * Registry overallStatus values, uppercased exactly as the store keeps them
 * (python/ingest/parse.py uppercases `statusModule.overallStatus`; the codes
 * are listed in crates/indexer/src/attributes.rs `STATUS_CODES`). `UNKNOWN`
 * also occurs in the v2 store, so it is offered too.
 */
export const STATUS_OPTIONS: FilterOption[] = [
  { value: 'RECRUITING', label: 'Recruiting' },
  { value: 'NOT_YET_RECRUITING', label: 'Not yet recruiting' },
  { value: 'ENROLLING_BY_INVITATION', label: 'Enrolling by invitation' },
  { value: 'ACTIVE_NOT_RECRUITING', label: 'Active, not recruiting' },
  { value: 'COMPLETED', label: 'Completed' },
  { value: 'TERMINATED', label: 'Terminated' },
  { value: 'SUSPENDED', label: 'Suspended' },
  { value: 'WITHDRAWN', label: 'Withdrawn' },
  { value: 'AVAILABLE', label: 'Available' },
  {
    value: 'NO_LONGER_AVAILABLE',
    label: 'No longer available',
  },
  {
    value: 'TEMPORARILY_NOT_AVAILABLE',
    label: 'Temporarily not available',
  },
  {
    value: 'APPROVED_FOR_MARKETING',
    label: 'Approved for marketing',
  },
  { value: 'WITHHELD', label: 'Withheld' },
  { value: 'UNKNOWN', label: 'Unknown status' },
]

/**
 * Registry phase codes as ClinicalTrials.gov writes them in
 * `designModule.phases`. The store keeps the uppercased, comma-joined list
 * (e.g. `PHASE2,PHASE3`), and the server matches `phase:` as a
 * case-insensitive substring, so `PHASE3` also finds multi-phase trials.
 */
export const PHASE_OPTIONS: FilterOption[] = [
  { value: 'EARLY_PHASE1', label: 'Early Phase 1' },
  { value: 'PHASE1', label: 'Phase 1' },
  { value: 'PHASE2', label: 'Phase 2' },
  { value: 'PHASE3', label: 'Phase 3' },
  { value: 'PHASE4', label: 'Phase 4' },
  { value: 'NA', label: 'Not applicable (NA)' },
]

/**
 * Country names listed in the v2 store (9000 registry studies). Sorted and
 * deduplicated from each record's `countries` field; refresh this list when
 * the registry snapshot changes.
 */
export const COUNTRY_NAMES: string[] = [
  'Afghanistan',
  'Albania',
  'Algeria',
  'Argentina',
  'Australia',
  'Austria',
  'Bahrain',
  'Bangladesh',
  'Belarus',
  'Belgium',
  'Benin',
  'Bolivia',
  'Bosnia and Herzegovina',
  'Botswana',
  'Brazil',
  'Bulgaria',
  'Burkina Faso',
  'Cambodia',
  'Cameroon',
  'Canada',
  'Chad',
  'Chile',
  'China',
  'Colombia',
  'Costa Rica',
  'Croatia',
  'Cuba',
  'Cyprus',
  'Czechia',
  'Denmark',
  'Dominican Republic',
  'Ecuador',
  'Egypt',
  'El Salvador',
  'Estonia',
  'Ethiopia',
  'Finland',
  'France',
  'French Guiana',
  'Gabon',
  'Georgia',
  'Germany',
  'Ghana',
  'Greece',
  'Grenada',
  'Guatemala',
  'Guinea',
  'Guinea-Bissau',
  'Honduras',
  'Hong Kong',
  'Hungary',
  'Iceland',
  'India',
  'Indonesia',
  'Iran',
  'Iraq',
  'Ireland',
  'Israel',
  'Italy',
  'Jamaica',
  'Japan',
  'Jordan',
  'Kazakhstan',
  'Kenya',
  'Kosovo',
  'Kyrgyzstan',
  'Latvia',
  'Lebanon',
  'Liechtenstein',
  'Lithuania',
  'Luxembourg',
  'Malawi',
  'Malaysia',
  'Mali',
  'Malta',
  'Martinique',
  'Mexico',
  'Moldova',
  'Monaco',
  'Mozambique',
  'Nepal',
  'Netherlands',
  'New Caledonia',
  'New Zealand',
  'Nicaragua',
  'Niger',
  'Nigeria',
  'North Macedonia',
  'Norway',
  'Oman',
  'Pakistan',
  'Palestinian Territories',
  'Panama',
  'Papua New Guinea',
  'Peru',
  'Philippines',
  'Poland',
  'Portugal',
  'Puerto Rico',
  'Qatar',
  'Reunion',
  'Romania',
  'Russia',
  'Rwanda',
  'Saudi Arabia',
  'Senegal',
  'Serbia',
  'Sierra Leone',
  'Singapore',
  'Slovakia',
  'Slovenia',
  'Solomon Islands',
  'South Africa',
  'South Korea',
  'South Sudan',
  'Spain',
  'Sri Lanka',
  'Sudan',
  'Suriname',
  'Sweden',
  'Switzerland',
  'Syria',
  'Taiwan',
  'Tanzania',
  'Thailand',
  'The Bahamas',
  'The Gambia',
  'Trinidad and Tobago',
  'Tunisia',
  'Turkey (Türkiye)',
  'Uganda',
  'Ukraine',
  'United Arab Emirates',
  'United Kingdom',
  'United States',
  'Uruguay',
  'Uzbekistan',
  'Venezuela',
  'Vietnam',
  'Zambia',
  'Zimbabwe',
]

/** Keys of the filters sent as `q` clauses. */
export type QueryFilterKey = 'status' | 'phase' | 'country'

/** Age bounds the UI accepts, in whole years. */
export const MIN_AGE_YEARS = 0
/** Upper age bound the UI accepts, in whole years. */
export const MAX_AGE_YEARS = 120

/** Sex values the search endpoint accepts (`sex` parameter). */
export const SEX_OPTIONS: FilterOption[] = [
  { value: 'female', label: 'Female' },
  { value: 'male', label: 'Male' },
  { value: 'other', label: 'Other' },
]

/** The filter selects the search endpoint can honor as `q` clauses, in query order. */
export const FILTER_FIELDS: Array<{
  key: QueryFilterKey
  id: string
  label: string
  options: FilterOption[]
}> = [
  { key: 'status', id: 'filter-status', label: 'Status', options: STATUS_OPTIONS },
  { key: 'phase', id: 'filter-phase', label: 'Phase', options: PHASE_OPTIONS },
  {
    key: 'country',
    id: 'filter-country',
    label: 'Country',
    options: COUNTRY_NAMES.map((name) => ({ value: name, label: name })),
  },
]

/**
 * Formats one filter value for the query language: values containing
 * whitespace are quoted, as the parser requires (`country:"United States"`).
 */
function formatFilterValue(value: string): string {
  return /\s/.test(value) ? `"${value}"` : value
}

/**
 * Composes the `q` string sent to the search API: the free-text query followed
 * by one clause per selected filter, e.g.
 * `diabetes status:RECRUITING phase:PHASE3 country:India`.
 */
export function composeQuery(base: string, filters: FilterValues): string {
  const clauses = FILTER_FIELDS.flatMap(({ key }) => {
    const value = filters[key]
    return value === '' ? [] : [`${key}:${formatFilterValue(value)}`]
  })
  return [base.trim(), ...clauses].filter((part) => part !== '').join(' ')
}

/** One active filter, ready for display. */
export interface ActiveFilter {
  key: keyof FilterValues
  label: string
  value: string
  optionLabel: string
}

/** Request parameters carrying the filters that are not `q` clauses. */
export interface SearchParamValues {
  /** Age in whole years (`age_years`). */
  ageYears?: number
  /** `female`, `male` or `other` (`sex`). */
  sex?: string
}

/**
 * Composes the `age_years` and `sex` request parameters: age when it is a
 * whole number in the accepted range, sex when one is selected. Out-of-range
 * age input is left out of the request.
 */
export function searchParams(filters: FilterValues): SearchParamValues {
  const params: SearchParamValues = {}
  const age = Number(filters.age)
  if (
    filters.age.trim() !== '' &&
    Number.isInteger(age) &&
    age >= MIN_AGE_YEARS &&
    age <= MAX_AGE_YEARS
  ) {
    params.ageYears = age
  }
  if (filters.sex !== '') params.sex = filters.sex
  return params
}

/** The selected filters with human-readable labels, in query order. */
export function activeFilters(filters: FilterValues): ActiveFilter[] {
  const clauses: ActiveFilter[] = FILTER_FIELDS.flatMap(({ key, label, options }) => {
    const value = filters[key]
    if (value === '') return []
    const option = options.find((candidate) => candidate.value === value)
    return [{ key, label, value, optionLabel: option?.label ?? value }]
  })
  const age = filters.age.trim()
  const ageFilters: ActiveFilter[] =
    age === '' ? [] : [{ key: 'age', label: 'Age', value: age, optionLabel: `${age} years` }]
  const sex = filters.sex
  const sexFilters: ActiveFilter[] =
    sex === ''
      ? []
      : [
          {
            key: 'sex',
            label: 'Sex',
            value: sex,
            optionLabel: SEX_OPTIONS.find((candidate) => candidate.value === sex)?.label ?? sex,
          },
        ]
  return [...clauses, ...ageFilters, ...sexFilters]
}
