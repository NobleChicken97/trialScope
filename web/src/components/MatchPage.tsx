import { useCallback, useEffect, useId, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { extractProfile, isAbortError, matchTrials } from '../api'
import type {
  ExtractedFieldKind,
  MatchEntry,
  MatchRequest,
  MatchResponse,
  MatchSex,
} from '../api'
import { sliceByteSpan } from '../lib/spans'
import {
  URL_WRITE_DELAY_MS,
  matchStateToParams,
  writeHashParams,
} from '../lib/urlstate'
import { useMatchFragmentState } from '../lib/fragmentState'
import { CopyLinkButton } from './CopyLinkButton'
import { EligibilityFlow } from './EligibilityFlow'
import { MatchResultCard } from './MatchResultCard'
import { PrintableMatchSummary } from './PrintableMatchSummary'
import { SuggestInput } from './SuggestInput'

/** Results requested per group. The server defaults to 50 and caps at 200. */
const MATCH_K = 20

/** Body cap enforced by the server (crates/server/src/matching.rs). */
const MAX_BODY_BYTES = 8 * 1024

/** One editable laboratory row. */
interface LabRow {
  /** Stable React key; never sent. */
  key: number
  name: string
  value: string
  unit: string
}

/** One field extracted from the notes, editable before submit. */
interface ExtractedRow {
  /** Stable React key; never sent. */
  key: number
  field: ExtractedFieldKind
  value: string
  span: [number, number]
  confidence: number
}

/** Display label of each extracted field kind. */
const FIELD_LABELS: Record<ExtractedFieldKind, string> = {
  age: 'Age',
  sex: 'Sex',
  condition: 'Condition',
  medication: 'Medication',
  lab: 'Lab value',
  performance_status: 'Performance status',
  pregnant: 'Pregnant',
}

/** All editable fields of the profile form. */
interface FormValues {
  age: string
  sex: '' | MatchSex
  conditions: string
  medications: string
  biomarkers: string
  labs: LabRow[]
  performanceStatus: string
  pregnant: '' | 'yes' | 'no'
  notes: string
}

/**
 * De-identified sample profile offered from the empty state. It matches the
 * demo data (age 45, female, breast cancer) and goes through the same form
 * state, validation and runMatch path as a hand-entered profile.
 */
const SAMPLE_PROFILE: FormValues = {
  age: '45',
  sex: 'female',
  conditions: 'breast cancer',
  medications: '',
  biomarkers: '',
  labs: [],
  performanceStatus: '',
  pregnant: '',
  notes: '',
}

/** Splits comma or newline separated free text into trimmed entries. */
function splitList(value: string): string[] {
  return value
    .split(/[,\n]/)
    .map((part) => part.trim())
    .filter((part) => part !== '')
}

/** Builds the API body from the form, omitting empty fields. */
function buildRequest(form: FormValues): MatchRequest {
  const body: MatchRequest = { k: MATCH_K }
  if (form.age.trim() !== '') body.age_years = Number(form.age)
  if (form.sex !== '') body.sex = form.sex

  const conditions = splitList(form.conditions)
  if (conditions.length > 0) body.conditions = conditions

  const medications = splitList(form.medications)
  if (medications.length > 0) body.medications = medications

  const biomarkers = splitList(form.biomarkers)
  if (biomarkers.length > 0) body.biomarkers = biomarkers

  const labs = form.labs
    .filter(
      (row) =>
        row.name.trim() !== '' || row.value.trim() !== '' || row.unit.trim() !== '',
    )
    .map((row) => ({
      name: row.name.trim(),
      value: Number(row.value),
      unit: row.unit.trim(),
    }))
  if (labs.length > 0) body.labs = labs

  if (form.performanceStatus !== '') {
    body.performance_status = Number(form.performanceStatus)
  }
  if (form.pregnant !== '') body.pregnant = form.pregnant === 'yes'
  if (form.notes.trim() !== '') body.notes = form.notes.trim()
  return body
}

/** The profile carried in a match link: `buildRequest` without the page-level k. */
function urlProfile(form: FormValues): MatchRequest {
  const profile = buildRequest(form)
  delete profile.k
  return profile
}

/** Fills the form from a profile parsed out of a link. */
function formFromProfile(profile: MatchRequest): FormValues {
  return {
    age: profile.age_years === undefined ? '' : String(profile.age_years),
    sex: profile.sex ?? '',
    conditions: profile.conditions?.join(', ') ?? '',
    medications: profile.medications?.join(', ') ?? '',
    biomarkers: profile.biomarkers?.join(', ') ?? '',
    labs: (profile.labs ?? []).map((lab, index) => ({
      key: index + 1,
      name: lab.name,
      value: String(lab.value),
      unit: lab.unit,
    })),
    performanceStatus:
      profile.performance_status === undefined
        ? ''
        : String(profile.performance_status),
    pregnant:
      profile.pregnant === undefined ? '' : profile.pregnant ? 'yes' : 'no',
    notes: profile.notes ?? '',
  }
}

/** Client-side checks mirroring the server limits. Returns error messages. */
function validate(form: FormValues, body: MatchRequest): string[] {
  const errors: string[] = []

  if (form.age.trim() !== '') {
    const age = Number(form.age)
    if (!Number.isInteger(age) || age < 0 || age > 120) {
      errors.push('Age must be a whole number between 0 and 120.')
    }
  }

  // Read from the merged body so an extracted field counts too. Missing sex
  // is not a conflict: pregnancy implies female when sex is unspecified.
  if (body.sex === 'male' && body.pregnant === true) {
    errors.push(
      'A profile cannot be both male and pregnant. Change sex or clear pregnancy.',
    )
  }

  form.labs.forEach((row, index) => {
    const empty =
      row.name.trim() === '' && row.value.trim() === '' && row.unit.trim() === ''
    if (empty) return
    const value = Number(row.value)
    if (
      row.name.trim() === '' ||
      row.unit.trim() === '' ||
      row.value.trim() === '' ||
      !Number.isFinite(value)
    ) {
      errors.push(
        `Lab row ${index + 1}: enter a name, a numeric value and a unit, or clear the row.`,
      )
    }
  })

  // A match needs free text to find candidate trials: at least one of
  // conditions, medications or notes. The server enforces the same rule
  // with a 400 for a structured-only profile.
  const hasSearchText =
    (body.conditions ?? []).some((entry) => entry.trim() !== '') ||
    (body.medications ?? []).some((entry) => entry.trim() !== '') ||
    (body.notes ?? '').trim() !== ''
  if (!hasSearchText) {
    errors.push(
      'Enter at least one condition, medication, or note: a match needs text to find candidate trials.',
    )
  }

  const bytes = new TextEncoder().encode(JSON.stringify(body)).length
  if (bytes > MAX_BODY_BYTES) {
    errors.push(
      `The profile is ${bytes} bytes; the API accepts at most ${MAX_BODY_BYTES}. Shorten the notes or the lists.`,
    )
  }

  return errors
}

/**
 * Merges the edited extracted rows into the request body.
 *
 * Mirrors the server rule: explicit form values win on conflict. Scalar
 * fields are only filled when the form left them empty; conditions,
 * medications and labs are appended when not already present.
 */
function applyExtracted(
  body: MatchRequest,
  rows: ExtractedRow[],
): { body: MatchRequest; errors: string[] } {
  const merged: MatchRequest = { ...body }
  const errors: string[] = []

  for (const row of rows) {
    const value = row.value.trim()
    switch (row.field) {
      case 'age': {
        if (merged.age_years === undefined) {
          const age = Number(value)
          if (!Number.isInteger(age) || age < 0 || age > 120) {
            errors.push(
              'The extracted age must be a whole number between 0 and 120.',
            )
          } else {
            merged.age_years = age
          }
        }
        break
      }
      case 'sex': {
        if (
          merged.sex === undefined &&
          (value === 'female' || value === 'male' || value === 'other')
        ) {
          merged.sex = value
        }
        break
      }
      case 'condition': {
        if (value !== '') {
          const conditions = merged.conditions ?? []
          const present = conditions.some(
            (entry) => entry.toLowerCase() === value.toLowerCase(),
          )
          if (!present) merged.conditions = [...conditions, value]
        }
        break
      }
      case 'medication': {
        if (value !== '') {
          const medications = merged.medications ?? []
          const present = medications.some(
            (entry) => entry.toLowerCase() === value.toLowerCase(),
          )
          if (!present) merged.medications = [...medications, value]
        }
        break
      }
      case 'lab': {
        const [name, rawValue, ...unitParts] = value.split(/\s+/)
        const labValue = Number(rawValue)
        if (
          name === undefined ||
          rawValue === undefined ||
          !Number.isFinite(labValue)
        ) {
          errors.push(`The extracted lab "${value}" must be "name value unit".`)
        } else {
          const labs = merged.labs ?? []
          const present = labs.some(
            (lab) => lab.name.toLowerCase() === name.toLowerCase(),
          )
          if (!present) {
            merged.labs = [
              ...labs,
              { name, value: labValue, unit: unitParts.join(' ') },
            ]
          }
        }
        break
      }
      case 'performance_status': {
        if (merged.performance_status === undefined) {
          const status = Number(value)
          if (Number.isInteger(status) && status >= 0 && status <= 4) {
            merged.performance_status = status
          }
        }
        break
      }
      case 'pregnant': {
        if (
          merged.pregnant === undefined &&
          (value === 'true' || value === 'false')
        ) {
          merged.pregnant = value === 'true'
        }
        break
      }
    }
  }

  return { body: merged, errors }
}

/** Typed editor for one extracted row. */
function ExtractedEditor({
  row,
  onChange,
}: {
  row: ExtractedRow
  onChange: (key: number, value: string) => void
}) {
  const label = `Extracted ${FIELD_LABELS[row.field]}`
  const change = (value: string) => onChange(row.key, value)

  switch (row.field) {
    case 'sex':
      return (
        <select
          aria-label={label}
          value={row.value}
          onChange={(event) => change(event.target.value)}
        >
          <option value="female">Female</option>
          <option value="male">Male</option>
          <option value="other">Other</option>
        </select>
      )
    case 'pregnant':
      return (
        <select
          aria-label={label}
          value={row.value}
          onChange={(event) => change(event.target.value)}
        >
          <option value="true">Yes</option>
          <option value="false">No</option>
        </select>
      )
    case 'performance_status':
      return (
        <select
          aria-label={label}
          value={row.value}
          onChange={(event) => change(event.target.value)}
        >
          {[0, 1, 2, 3, 4].map((status) => (
            <option key={status} value={String(status)}>
              {status}
            </option>
          ))}
        </select>
      )
    case 'age':
      return (
        <input
          aria-label={label}
          type="number"
          min={0}
          max={120}
          step={1}
          value={row.value}
          onChange={(event) => change(event.target.value)}
        />
      )
    default:
      return (
        <input
          aria-label={label}
          type="text"
          maxLength={120}
          placeholder={row.field === 'lab' ? 'name value unit' : undefined}
          value={row.value}
          onChange={(event) => change(event.target.value)}
        />
      )
  }
}

/** Content warning shown before any profile field (docs/safety.md section 3). */
function ContentWarning() {
  return (
    <div
      className="content-warning"
      role="note"
      aria-label="Before you enter a profile"
    >
      <p className="mono-label content-warning__label">
        Before you enter a profile
      </p>
      <span className="content-warning__glyph" aria-hidden="true">
        !
      </span>
      <div className="content-warning__body">
        <p>
          <strong>Not medical advice.</strong> Do not enter names or
          identifying information. Profiles are processed in memory and never
          stored.
        </p>
        <p>
          Results keep the uncertainty: a trial may be eligible based on the
          information provided. The registry entry and a clinician are the
          authority.
        </p>
      </div>
    </div>
  )
}

/**
 * Removing one chip removes that entry from the comma-separated form value.
 * The text field keeps every existing behaviour; the chips are a second,
 * more legible view of the same value.
 */
function EntryChips({
  label,
  value,
  onRemove,
}: {
  label: string
  value: string
  onRemove: (index: number) => void
}) {
  const entries = splitList(value)
  if (entries.length === 0) return null
  return (
    <ul className="entry-chips" aria-label={`${label} entries`}>
      {entries.map((entry, index) => (
        <li key={`${entry}-${index}`} className="entry-chip">
          <span className="entry-chip__text">{entry}</span>
          <button
            type="button"
            className="entry-chip__remove"
            aria-label={`Remove ${label.toLowerCase()} ${entry}`}
            onClick={() => onRemove(index)}
          >
            <span aria-hidden="true">×</span>
          </button>
        </li>
      ))}
    </ul>
  )
}

/** Visible key for the three-valued criteria and the false-exclusion bias. */
function VerdictLegend() {
  return (
    <section className="match-legend" aria-labelledby="match-legend-heading">
      <h2 id="match-legend-heading" className="mono-label match-legend__title">
        How to read this
      </h2>
      <dl className="match-legend__list">
        <div className="match-legend__item">
          <dt>
            <span className="match-legend__glyph match-legend__glyph--satisfied" aria-hidden="true">
              ✓
            </span>
            <span>Satisfied</span>
          </dt>
          <dd>The information provided meets the criterion as written.</dd>
        </div>
        <div className="match-legend__item">
          <dt>
            <span className="match-legend__glyph match-legend__glyph--violated" aria-hidden="true">
              ×
            </span>
            <span>Violated</span>
          </dt>
          <dd>
            The information provided conflicts with the criterion. A trial with
            a violated criterion is grouped as likely ineligible.
          </dd>
        </div>
        <div className="match-legend__item">
          <dt>
            <span className="match-legend__glyph match-legend__glyph--unknown" aria-hidden="true">
              ?
            </span>
            <span>Unknown</span>
          </dt>
          <dd>
            The profile does not say, so the criterion stays open. Unknown
            criteria are counted in their own group and are never treated as
            exclusions.
          </dd>
        </div>
        <div className="match-legend__item match-legend__bias">
          <dt>False-exclusion bias</dt>
          <dd>
            Missing information must not hide a trial. We prefer to show a trial
            with its unknowns, in possibly eligible, over excluding it on
            information the profile never provided.
          </dd>
        </div>
      </dl>
    </section>
  )
}

/** Loading skeleton shaped like the three verdict panels. */
function MatchSkeleton() {
  return (
    <div className="match-skeleton" aria-hidden="true">
      {[0, 1, 2].map((panel) => (
        <div className="match-skeleton__panel" key={panel}>
          <span className="skeleton-bar skeleton-bar--label" />
          <span className="skeleton-bar skeleton-bar--heading" />
          <span className="skeleton-bar skeleton-bar--line" />
          <span className="skeleton-bar skeleton-bar--meta" />
        </div>
      ))}
    </div>
  )
}

interface MatchGroupProps {
  title: string
  tone: 'positive' | 'caution' | 'negative'
  kicker: string
  flag: string
  glyph: string
  entries: MatchEntry[]
  wording: string
  safety: string
  /** Opens the trial sheet from a match card, when the page provides it. */
  onOpenTrial?: (nctId: string) => void
}

/**
 * One verdict panel: a mono kicker, a display count, a status flag stated in
 * words and glyph, the server wording, hairline result rows and the safety
 * statement. Status never depends on colour.
 */
function MatchGroup({
  title,
  tone,
  kicker,
  flag,
  glyph,
  entries,
  wording,
  safety,
  onOpenTrial,
}: MatchGroupProps) {
  const headingId = useId()
  return (
    <section
      className={`verdict-panel verdict-panel--${tone}`}
      aria-labelledby={headingId}
    >
      <header className="verdict-panel__head">
        <div className="verdict-panel__heading">
          <p className="mono-label verdict-panel__kicker">{kicker}</p>
          <h2 id={headingId}>
            {title}
            <span className="visually-hidden"> ({entries.length})</span>
          </h2>
        </div>
        <p className="verdict-panel__count" aria-hidden="true">
          {String(entries.length).padStart(2, '0')}
        </p>
      </header>

      <p className="verdict-panel__flag">
        <span className="verdict-panel__glyph" aria-hidden="true">
          {glyph}
        </span>
        <span>{flag}</span>
      </p>

      <p className="group-wording">{wording}</p>

      {entries.length === 0 ? (
        <p className="hint">No trials in this group.</p>
      ) : (
        <div className="match-cards">
          {entries.map((entry) => (
            <MatchResultCard
              key={`${entry.nct_id}-${entry.verdict}`}
              entry={entry}
              onOpenTrial={onOpenTrial}
            />
          ))}
        </div>
      )}

      <p className="group-safety">{safety}</p>
    </section>
  )
}

/** Match mode: profile form, client validation and grouped eligibility results. */
interface MatchPageProps {
  /** Opens the trial sheet from a match card, when the app provides it. */
  onOpenTrial?: (nctId: string) => void
}

export function MatchPage({ onOpenTrial }: MatchPageProps = {}) {
  const fragment = useMatchFragmentState()
  const urlState = fragment.state
  const urlKey = matchStateToParams(urlState).toString()
  const [form, setForm] = useState<FormValues>(() =>
    formFromProfile(urlState.profile),
  )
  const [includeNotes, setIncludeNotes] = useState(urlState.includeNotes)
  const [response, setResponse] = useState<MatchResponse | null>(null)
  const [errors, setErrors] = useState<string[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [extracted, setExtracted] = useState<ExtractedRow[]>([])
  const [extracting, setExtracting] = useState(false)
  const [extractError, setExtractError] = useState<string | null>(null)
  const inFlight = useRef<AbortController | null>(null)
  const extractInFlight = useRef<AbortController | null>(null)
  const nextLabKey = useRef((urlState.profile.labs?.length ?? 0) + 1)
  const nextExtractedKey = useRef(1)
  /** Latest form fields, read by the URL-sync effect without rerunning it. */
  const latestForm = useRef({ form, includeNotes })
  latestForm.current = { form, includeNotes }
  const validationAlertRef = useRef<HTMLDivElement>(null)
  const matchErrorRef = useRef<HTMLDivElement>(null)
  const matchResultsRef = useRef<HTMLParagraphElement>(null)
  const formId = useId()
  // A failed submit can happen while the reader is at the top of the page or
  // already scrolled past the alert. Move focus to the alert (so screen
  // readers announce it and keyboard users land on it) and scroll it into
  // view instead of leaving the reader staring at an unchanged viewport.
  useEffect(() => {
    const alert =
      errors.length > 0
        ? validationAlertRef.current
        : error !== null
          ? matchErrorRef.current
          : null
    if (!alert) return
    alert.focus({ preventScroll: true })
    alert.scrollIntoView?.({ block: 'center', behavior: 'auto' })
  }, [errors, error])

  // Below 1024px the results stack under the form, so a successful match
  // would otherwise leave the reader staring at an unchanged viewport.
  // Mirror the alert pattern above: move focus to the results status and
  // scroll it into view. On wider layouts the panels are already beside
  // the form, so nothing visible happens. `matchMedia` is absent in some
  // jsdom/hardened environments; there this is a no-op.
  useEffect(() => {
    if (!response || loading) return
    if (typeof window.matchMedia !== 'function') return
    if (!window.matchMedia('(max-width: 1023px)').matches) return
    const target = matchResultsRef.current
    if (!target) return
    target.focus({ preventScroll: true })
    target.scrollIntoView?.({ block: 'start', behavior: 'auto' })
  }, [response, loading])

  useEffect(
    () => () => {
      inFlight.current?.abort()
      extractInFlight.current?.abort()
    },
    [],
  )

  // Restore the profile the URL describes: when the post-hydration client
  // snapshot replaces the fixed prerender snapshot, and on back/forward or a
  // hand-edited hash. Events that parse to the form already shown are ignored.
  // Key of the form shown before a restore (the shell's empty key during
  // hydration). The URL writer waits while the fields still match it.
  const pendingUrl = useRef<string | null>(null)
  useEffect(() => {
    if (!fragment.client) return
    const currentKey = matchStateToParams({
      profile: urlProfile(latestForm.current.form),
      includeNotes: latestForm.current.includeNotes,
    }).toString()
    if (currentKey === urlKey) {
      pendingUrl.current = null
      return
    }
    pendingUrl.current = currentKey
    setForm(formFromProfile(urlState.profile))
    setIncludeNotes(urlState.includeNotes)
    setExtracted([])
    setExtractError(null)
    nextLabKey.current = (urlState.profile.labs?.length ?? 0) + 1
  }, [fragment, urlKey, urlState])

  // Keep the URL in step with the form, without flooding the history. After
  // hydration the shell's empty form is not written back over a profile that
  // has not been applied yet; once applied, the URL state is written unchanged.
  useEffect(() => {
    if (!fragment.client) return
    const params = matchStateToParams({
      profile: urlProfile(form),
      includeNotes,
    }).toString()
    if (pendingUrl.current !== null) {
      if (params === pendingUrl.current) return
      pendingUrl.current = null
    }
    const targetHash = params === '' ? '' : `#${params}`
    const scheduledHash = window.location.hash
    const timer = window.setTimeout(() => {
      // A navigation that changed the URL since this write was scheduled
      // supersedes it; never overwrite the address the reader moved to.
      const current = window.location.hash
      if (current !== scheduledHash && current !== targetHash) return
      writeHashParams('match', new URLSearchParams(params))
    }, URL_WRITE_DELAY_MS)
    return () => window.clearTimeout(timer)
  }, [fragment, form, includeNotes])

  const runMatch = useCallback(async (body: MatchRequest) => {
    inFlight.current?.abort()
    const controller = new AbortController()
    inFlight.current = controller
    setLoading(true)
    setError(null)
    try {
      const next = await matchTrials(body, controller.signal)
      setResponse(next)
    } catch (caught) {
      if (!isAbortError(caught)) {
        setError(caught instanceof Error ? caught.message : 'Match failed')
      }
    } finally {
      if (inFlight.current === controller) setLoading(false)
    }
  }, [])

  const runExtraction = useCallback(async (notes: string) => {
    extractInFlight.current?.abort()
    if (notes.trim() === '') {
      setExtracted([])
      setExtractError(null)
      return
    }
    const controller = new AbortController()
    extractInFlight.current = controller
    setExtracting(true)
    setExtractError(null)
    try {
      const result = await extractProfile(notes, controller.signal)
      if (!controller.signal.aborted) {
        const rows: ExtractedRow[] = []
        for (const field of result.extracted) {
          rows.push({ key: nextExtractedKey.current, ...field })
          nextExtractedKey.current += 1
        }
        setExtracted(rows)
      }
    } catch (caught) {
      if (!isAbortError(caught) && !controller.signal.aborted) {
        setExtracted([])
        setExtractError(
          'Could not read fields from the notes. Fill the form fields manually.',
        )
      }
    } finally {
      if (extractInFlight.current === controller) setExtracting(false)
    }
  }, [])

  function update<K extends keyof FormValues>(key: K, value: FormValues[K]) {
    setForm((current) => ({ ...current, [key]: value }))
  }

  function updateNotes(value: string) {
    update('notes', value)
    // The rows describe the previous notes; they are recomputed on blur.
    setExtracted([])
    setExtractError(null)
  }

  function updateExtracted(key: number, value: string) {
    setExtracted((current) =>
      current.map((row) => (row.key === key ? { ...row, value } : row)),
    )
  }

  function removeExtracted(key: number) {
    setExtracted((current) => current.filter((row) => row.key !== key))
  }

  function removeEntry(
    key: 'conditions' | 'medications' | 'biomarkers',
    index: number,
  ) {
    setForm((current) => {
      const entries = splitList(current[key])
      entries.splice(index, 1)
      return { ...current, [key]: entries.join(', ') }
    })
  }

  function updateLab(key: number, field: 'name' | 'value' | 'unit', value: string) {
    setForm((current) => ({
      ...current,
      labs: current.labs.map((row) =>
        row.key === key ? { ...row, [field]: value } : row,
      ),
    }))
  }

  function addLab() {
    const key = nextLabKey.current
    nextLabKey.current += 1
    setForm((current) => ({
      ...current,
      labs: [...current.labs, { key, name: '', value: '', unit: '' }],
    }))
  }

  function removeLab(key: number) {
    setForm((current) => ({
      ...current,
      labs: current.labs.filter((row) => row.key !== key),
    }))
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)
    const base = buildRequest(form)
    const { body, errors: extractedErrors } = applyExtracted(base, extracted)
    const nextErrors = [...validate(form, body), ...extractedErrors]
    setErrors(nextErrors)
    if (nextErrors.length === 0) void runMatch(body)
  }

  /**
   * Fills the form from the sample profile and runs the match exactly like
   * a manual submit. The sample has no notes, so there is no extraction
   * step; validation and runMatch are the same path handleSubmit uses.
   */
  function runSampleProfile() {
    const sample: FormValues = { ...SAMPLE_PROFILE, labs: [] }
    setForm(sample)
    setExtracted([])
    setExtractError(null)
    setError(null)
    const body = buildRequest(sample)
    const nextErrors = validate(sample, body)
    setErrors(nextErrors)
    if (nextErrors.length === 0) void runMatch(body)
  }

  /** Flushes the pending URL write and returns the absolute link. */
  function copyLink(): string {
    writeHashParams(
      'match',
      matchStateToParams({ profile: urlProfile(form), includeNotes }),
    )
    return window.location.href
  }

  const total =
    (response?.likely_eligible.length ?? 0) +
    (response?.possibly_eligible.length ?? 0) +
    (response?.likely_ineligible.length ?? 0)

  return (
    <section className="match-section" aria-labelledby={`${formId}-heading`}>
      <header className="match-head">
        <p className="mono-label match-head__kicker">Match</p>
        <h1 id={`${formId}-heading`}>Match a profile to trials</h1>
        <p className="match-head__lede">
          Describe a profile and see which trials may be eligible based on the
          information provided. Every verdict keeps its criteria, including the
          ones the profile does not answer.
        </p>
        <p className="hint match-head__hint">
          All profile fields are optional except one of: a condition, a
          medication, or a note.
        </p>
      </header>

      <ContentWarning />

      <div className="match-layout">
        <div className="match-profile">
          <form className="match-form" onSubmit={handleSubmit} noValidate>
            <fieldset className="match-fieldset">
              <legend>
                <span className="match-fieldset__index" aria-hidden="true">
                  01
                </span>{' '}
                About the profile
              </legend>
              <p className="hint">
                Optional. Age, sex, performance status and pregnancy can be
                left blank.
              </p>

              <div className="match-rows">
                <div className="match-row">
                  <label htmlFor={`${formId}-age`}>Age (years)</label>
                  <input
                    id={`${formId}-age`}
                    type="number"
                    min={0}
                    max={120}
                    step={1}
                    inputMode="numeric"
                    value={form.age}
                    onChange={(event) => update('age', event.target.value)}
                  />
                </div>

                <div className="match-row">
                  <label htmlFor={`${formId}-sex`}>Sex</label>
                  <select
                    id={`${formId}-sex`}
                    value={form.sex}
                    onChange={(event) =>
                      update('sex', event.target.value as FormValues['sex'])
                    }
                  >
                    <option value="">Not provided</option>
                    <option value="female">Female</option>
                    <option value="male">Male</option>
                    <option value="other">Other</option>
                  </select>
                </div>

                <div className="match-row">
                  <label htmlFor={`${formId}-performance`}>
                    Performance status (ECOG)
                  </label>
                  <select
                    id={`${formId}-performance`}
                    value={form.performanceStatus}
                    onChange={(event) =>
                      update('performanceStatus', event.target.value)
                    }
                  >
                    <option value="">Not provided</option>
                    <option value="0">0 - Fully active</option>
                    <option value="1">1 - Strenuous activity limited</option>
                    <option value="2">2 - Up and about, cannot work</option>
                    <option value="3">3 - Limited self-care</option>
                    <option value="4">4 - Fully disabled</option>
                  </select>
                </div>

                <div className="match-row">
                  <label htmlFor={`${formId}-pregnant`}>Pregnant</label>
                  <select
                    id={`${formId}-pregnant`}
                    value={form.pregnant}
                    onChange={(event) =>
                      update(
                        'pregnant',
                        event.target.value as FormValues['pregnant'],
                      )
                    }
                  >
                    <option value="">Not provided</option>
                    <option value="yes">Yes</option>
                    <option value="no">No</option>
                  </select>
                </div>
              </div>
            </fieldset>

            <fieldset className="match-fieldset">
              <legend>
                <span className="match-fieldset__index" aria-hidden="true">
                  02
                </span>{' '}
                Conditions and medications
              </legend>

              <div className="match-field">
                <label htmlFor={`${formId}-conditions`}>Conditions</label>
                <SuggestInput
                  id={`${formId}-conditions`}
                  value={form.conditions}
                  onChange={(next) => update('conditions', next)}
                  inputProps={{
                    type: 'text',
                    maxLength: 500,
                    placeholder: 'e.g. type 2 diabetes, hypertension',
                  }}
                />
                <EntryChips
                  label="Condition"
                  value={form.conditions}
                  onRemove={(index) => removeEntry('conditions', index)}
                />
                <p className="hint">Separate entries with commas.</p>
              </div>

              <div className="match-field">
                <label htmlFor={`${formId}-medications`}>Medications</label>
                <SuggestInput
                  id={`${formId}-medications`}
                  value={form.medications}
                  onChange={(next) => update('medications', next)}
                  inputProps={{
                    type: 'text',
                    maxLength: 500,
                    placeholder: 'e.g. metformin, lisinopril',
                  }}
                />
                <EntryChips
                  label="Medication"
                  value={form.medications}
                  onRemove={(index) => removeEntry('medications', index)}
                />
                <p className="hint">
                  Current and past medications, comma separated.
                </p>
              </div>

              <div className="match-field">
                <label htmlFor={`${formId}-biomarkers`}>Biomarkers</label>
                <SuggestInput
                  id={`${formId}-biomarkers`}
                  value={form.biomarkers}
                  onChange={(next) => update('biomarkers', next)}
                  inputProps={{
                    type: 'text',
                    maxLength: 500,
                    placeholder: 'e.g. EGFR T790M, HER2-positive',
                  }}
                />
                <EntryChips
                  label="Biomarker"
                  value={form.biomarkers}
                  onRemove={(index) => removeEntry('biomarkers', index)}
                />
                <p className="hint">
                  Known biomarker test results, exactly as reported (e.g. EGFR
                  T790M, HER2-positive). Optional — leave blank if not tested
                  or unknown; blank is treated as not checked, not as negative.
                  This does not confirm eligibility for any trial. Separate
                  entries with commas.
                </p>
              </div>
            </fieldset>

            <fieldset className="match-fieldset">
              <legend>
                <span className="match-fieldset__index" aria-hidden="true">
                  03
                </span>{' '}
                Laboratory values
              </legend>
              <p className="hint">
                Optional. A row needs a name, a numeric value and a unit.
              </p>

              {form.labs.length === 0 && (
                <p className="hint">No lab values added.</p>
              )}

              <ul className="lab-rows">
                {form.labs.map((row, index) => (
                  <li key={row.key} className="lab-row">
                    <div className="lab-cell">
                      <label htmlFor={`${formId}-lab-name-${row.key}`}>
                        Lab name {index + 1}
                      </label>
                      <input
                        id={`${formId}-lab-name-${row.key}`}
                        type="text"
                        maxLength={80}
                        placeholder="creatinine"
                        value={row.name}
                        onChange={(event) =>
                          updateLab(row.key, 'name', event.target.value)
                        }
                      />
                    </div>
                    <div className="lab-cell">
                      <label htmlFor={`${formId}-lab-value-${row.key}`}>
                        Value {index + 1}
                      </label>
                      <input
                        id={`${formId}-lab-value-${row.key}`}
                        type="number"
                        step="any"
                        placeholder="1.0"
                        value={row.value}
                        onChange={(event) =>
                          updateLab(row.key, 'value', event.target.value)
                        }
                      />
                    </div>
                    <div className="lab-cell">
                      <label htmlFor={`${formId}-lab-unit-${row.key}`}>
                        Unit {index + 1}
                      </label>
                      <input
                        id={`${formId}-lab-unit-${row.key}`}
                        type="text"
                        maxLength={20}
                        placeholder="mg/dL"
                        value={row.unit}
                        onChange={(event) =>
                          updateLab(row.key, 'unit', event.target.value)
                        }
                      />
                    </div>
                    <button
                      type="button"
                      className="row-remove"
                      aria-label={`Remove lab row ${index + 1}`}
                      onClick={() => removeLab(row.key)}
                    >
                      Remove
                    </button>
                  </li>
                ))}
              </ul>

              <button type="button" className="secondary-button" onClick={addLab}>
                Add lab value
              </button>
            </fieldset>

            <fieldset className="match-fieldset">
              <legend>
                <span className="match-fieldset__index" aria-hidden="true">
                  04
                </span>{' '}
                Notes
              </legend>
              <div className="match-field">
                <label htmlFor={`${formId}-notes`}>Free-text notes</label>
                <textarea
                  id={`${formId}-notes`}
                  rows={4}
                  maxLength={2000}
                  placeholder="Anything else that may matter. Do not include names or identifying information."
                  value={form.notes}
                  onChange={(event) => updateNotes(event.target.value)}
                  onBlur={() => void runExtraction(form.notes)}
                />
                <p className="hint match-hint--privacy">
                  <span className="mono-label">Never stored</span> - notes are
                  read in memory and scanned for the fields below when you
                  leave the box.
                </p>
              </div>
            </fieldset>

            {(extracted.length > 0 || extracting || extractError !== null) && (
              <section
                className="extracted-panel"
                aria-labelledby={`${formId}-extracted`}
              >
                <div className="extracted-panel__head">
                  <p className="mono-label">Extracted</p>
                  <h2 id={`${formId}-extracted`}>Fields found in your notes</h2>
                </div>
                <p className="hint">
                  Check what was understood. Edit or remove anything that is
                  wrong; values you typed in the form above take precedence.
                </p>

                {extracting && <p className="hint">Reading the notes…</p>}
                {extractError !== null && <p className="hint">{extractError}</p>}

                {extracted.length > 0 && (
                  <table className="extracted-table">
                    <caption className="visually-hidden">
                      Fields recognised in the notes, with their source text
                      and confidence.
                    </caption>
                    <thead>
                      <tr>
                        <th scope="col">Field</th>
                        <th scope="col">Value (editable)</th>
                        <th scope="col">Confidence</th>
                        <th scope="col">Actions</th>
                      </tr>
                    </thead>
                    <tbody>
                      {extracted.map((row) => (
                        <tr key={row.key}>
                          <th scope="row">
                            <span>{FIELD_LABELS[row.field]}</span>
                            <code className="extracted-source">
                              {sliceByteSpan(form.notes, row.span) || '—'}
                            </code>
                          </th>
                          <td>
                            <ExtractedEditor
                              row={row}
                              onChange={updateExtracted}
                            />
                          </td>
                          <td>
                            <span className="confidence-chip">
                              {row.confidence.toFixed(2)}
                            </span>
                          </td>
                          <td>
                            <button
                              type="button"
                              className="secondary-button"
                              aria-label={`Remove extracted ${FIELD_LABELS[row.field]}`}
                              onClick={() => removeExtracted(row.key)}
                            >
                              Remove
                            </button>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </section>
            )}

            {errors.length > 0 && (
              <div
                ref={validationAlertRef}
                className="error"
                role="alert"
                tabIndex={-1}
              >
                <p className="mono-label error__label">Check the profile</p>
                <ul>
                  {errors.map((message) => (
                    <li key={message}>{message}</li>
                  ))}
                </ul>
              </div>
            )}

            <button type="submit" className="match-submit" disabled={loading}>
              {loading ? 'Matching…' : 'Match trials'}
            </button>
          </form>

          <section className="share-profile" aria-labelledby={`${formId}-share`}>
            <p className="mono-label">Share</p>
            <h2 id={`${formId}-share`}>Share this profile</h2>
            <label className="checkbox">
              <input
                type="checkbox"
                checked={includeNotes}
                onChange={(event) => setIncludeNotes(event.target.checked)}
              />
              Include notes in link
            </label>
            <CopyLinkButton
              getLink={copyLink}
              warning="The link contains the profile you entered - share it only if that is okay."
            />
          </section>
        </div>

        <div className="match-output">
          <EligibilityFlow />
          <section className="match-results" aria-label="Match results">
            {response && (
              <>
                <p
                  ref={matchResultsRef}
                  tabIndex={-1}
                  className="result-count"
                  role="status"
                  aria-live="polite"
                >
                  {loading
                    ? 'Matching…'
                    : `Showing ${total} matched trial${total === 1 ? '' : 's'} in ${response.took_ms} ms, at most ${MATCH_K} per group: ${response.likely_eligible.length} likely eligible, ${response.possibly_eligible.length} possibly eligible, ${response.likely_ineligible.length} likely ineligible.`}
                </p>
                <button
                  type="button"
                  className="secondary-button match-print-button"
                  onClick={() => window.print()}
                >
                  Print eligibility summary
                </button>
              </>
            )}

            <VerdictLegend />

            {error !== null && (
              <div
                ref={matchErrorRef}
                className="match-state match-state--error"
                role="alert"
                tabIndex={-1}
              >
                <p className="mono-label match-state__kicker">Match failed</p>
                <p className="match-state__title">{error}</p>
                <p className="hint">
                  The profile stays in memory only. Adjust it and try again.
                </p>
              </div>
            )}

            {!response && !loading && error === null && (
              <div className="match-state match-state--empty">
                <p className="mono-label match-state__kicker">
                  Awaiting profile
                </p>
                <p className="match-state__title">No results yet.</p>
                <p className="hint">
                  Enter at least one condition, medication, or note on the
                  left and run the match. Other fields are optional; unknowns
                  stay visible instead of excluding a trial.
                </p>
                <button
                  type="button"
                  className="secondary-button match-state__sample"
                  onClick={runSampleProfile}
                  disabled={loading}
                >
                  Use a sample profile
                </button>
              </div>
            )}

            {loading && response === null && (
              <div className="match-state match-state--loading">
                <p className="mono-label match-state__kicker" role="status">
                  Matching the profile against the rule set…
                </p>
                <MatchSkeleton />
              </div>
            )}

            {response && (
              <>
                {total === 0 && !loading && (
                  <div className="results-empty">
                    <p className="mono-label results-empty__label">No matches</p>
                    <p className="results-empty__title">
                      No trials matched this profile.
                    </p>
                    <p className="hint">
                      Add a condition, a medication or a lab value, or treat the
                      empty groups as a signal to check the notes.
                    </p>
                  </div>
                )}

                <div className="verdict-panels">
                  <MatchGroup
                    title="Likely eligible"
                    tone="positive"
                    kicker="Verdict 01 / few unknowns"
                    flag="No criterion counts against this group"
                    glyph="✓"
                    entries={response.likely_eligible}
                    wording={response.wording}
                    safety={response.safety}
                    onOpenTrial={onOpenTrial}
                  />
                  <MatchGroup
                    title="Possibly eligible"
                    tone="caution"
                    kicker="Verdict 02 / unknowns remain"
                    flag="No criterion counts against this group"
                    glyph="?"
                    entries={response.possibly_eligible}
                    wording={response.wording}
                    safety={response.safety}
                    onOpenTrial={onOpenTrial}
                  />
                  <MatchGroup
                    title="Likely ineligible"
                    tone="negative"
                    kicker="Verdict 03 / criteria count against"
                    flag="At least one criterion counts against this group"
                    glyph="×"
                    entries={response.likely_ineligible}
                    wording={response.wording}
                    safety={response.safety}
                    onOpenTrial={onOpenTrial}
                  />
                </div>
              </>
            )}
          </section>

          {response && <PrintableMatchSummary response={response} />}
        </div>
      </div>
    </section>
  )
}
