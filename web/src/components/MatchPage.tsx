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
  hashParams,
  matchStateFromParams,
  matchStateToParams,
  writeHashParams,
} from '../lib/urlstate'
import { CopyLinkButton } from './CopyLinkButton'
import { MatchResultCard } from './MatchResultCard'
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
  labs: LabRow[]
  performanceStatus: string
  pregnant: '' | 'yes' | 'no'
  notes: string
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

  const filled = Object.keys(body).filter((key) => key !== 'k')
  if (filled.length === 0) {
    errors.push(
      'Enter at least one detail: age, sex, conditions, medications, a lab value, performance status, pregnancy or notes.',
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
      <span className="content-warning-icon" aria-hidden="true">
        !
      </span>
      <div>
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

interface MatchGroupProps {
  title: string
  tone: 'positive' | 'caution' | 'negative'
  entries: MatchEntry[]
  wording: string
  safety: string
}

/** One verdict group: heading with count, server wording, cards and safety. */
function MatchGroup({ title, tone, entries, wording, safety }: MatchGroupProps) {
  const headingId = useId()
  return (
    <section
      className={`match-group match-group--${tone}`}
      aria-labelledby={headingId}
    >
      <h2 id={headingId}>
        {title} ({entries.length})
      </h2>
      <p className="group-wording">{wording}</p>

      {entries.length === 0 ? (
        <p className="hint">No trials in this group.</p>
      ) : (
        <div className="match-cards">
          {entries.map((entry) => (
            <MatchResultCard
              key={`${entry.nct_id}-${entry.verdict}`}
              entry={entry}
            />
          ))}
        </div>
      )}

      <p className="group-safety">{safety}</p>
    </section>
  )
}

/** Match mode: profile form, client validation and grouped eligibility results. */
export function MatchPage() {
  const [initial] = useState(() =>
    matchStateFromParams(hashParams(window.location.hash)),
  )
  const [form, setForm] = useState<FormValues>(() =>
    formFromProfile(initial.profile),
  )
  const [includeNotes, setIncludeNotes] = useState(initial.includeNotes)
  const [response, setResponse] = useState<MatchResponse | null>(null)
  const [errors, setErrors] = useState<string[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [extracted, setExtracted] = useState<ExtractedRow[]>([])
  const [extracting, setExtracting] = useState(false)
  const [extractError, setExtractError] = useState<string | null>(null)
  const inFlight = useRef<AbortController | null>(null)
  const extractInFlight = useRef<AbortController | null>(null)
  const nextLabKey = useRef((initial.profile.labs?.length ?? 0) + 1)
  const nextExtractedKey = useRef(1)
  const formId = useId()

  useEffect(
    () => () => {
      inFlight.current?.abort()
      extractInFlight.current?.abort()
    },
    [],
  )

  // Back/forward and hand-edited hashes restore the profile they describe.
  // Events that parse to the form already shown are ignored.
  useEffect(() => {
    function handleHashChange() {
      const next = matchStateFromParams(hashParams(window.location.hash))
      const current = matchStateToParams({
        profile: urlProfile(form),
        includeNotes,
      })
      if (matchStateToParams(next).toString() === current.toString()) return
      setForm(formFromProfile(next.profile))
      setIncludeNotes(next.includeNotes)
      setExtracted([])
      setExtractError(null)
      nextLabKey.current = (next.profile.labs?.length ?? 0) + 1
    }
    window.addEventListener('hashchange', handleHashChange)
    return () => window.removeEventListener('hashchange', handleHashChange)
  }, [form, includeNotes])

  // Keep the URL in step with the form, without flooding the history.
  useEffect(() => {
    const params = matchStateToParams({
      profile: urlProfile(form),
      includeNotes,
    })
    const timer = window.setTimeout(
      () => writeHashParams('match', params),
      URL_WRITE_DELAY_MS,
    )
    return () => window.clearTimeout(timer)
  }, [form, includeNotes])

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
    const base = buildRequest(form)
    const { body, errors: extractedErrors } = applyExtracted(base, extracted)
    const nextErrors = [...validate(form, body), ...extractedErrors]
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
      <h1 id={`${formId}-heading`}>Match a profile to trials</h1>
      <ContentWarning />

      <form className="match-form" onSubmit={handleSubmit} noValidate>
        <fieldset className="match-fieldset">
          <legend>About the profile</legend>

          <div className="match-grid">
            <div className="field">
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

            <div className="field">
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

            <div className="field">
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

            <div className="field">
              <label htmlFor={`${formId}-pregnant`}>Pregnant</label>
              <select
                id={`${formId}-pregnant`}
                value={form.pregnant}
                onChange={(event) =>
                  update('pregnant', event.target.value as FormValues['pregnant'])
                }
              >
                <option value="">Not provided</option>
                <option value="yes">Yes</option>
                <option value="no">No</option>
              </select>
            </div>
          </div>

          <div className="field">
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
            <p className="hint">Separate entries with commas.</p>
          </div>

          <div className="field">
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
            <p className="hint">Current and past medications, comma separated.</p>
          </div>
        </fieldset>

        <fieldset className="match-fieldset">
          <legend>Laboratory values</legend>
          <p className="hint">
            Optional. A row needs a name, a numeric value and a unit.
          </p>

          {form.labs.length === 0 && (
            <p className="hint">No lab values added.</p>
          )}

          <ul className="lab-rows">
            {form.labs.map((row, index) => (
              <li key={row.key} className="lab-row">
                <div className="field">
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
                <div className="field">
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
                <div className="field">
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
                  className="lab-remove"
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
          <legend>Notes</legend>
          <div className="field">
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
            <p className="hint">
              Notes help find candidate trials and are scanned for the fields
              below when you leave the box; they are not stored.
            </p>
          </div>
        </fieldset>

        {(extracted.length > 0 || extracting || extractError !== null) && (
          <fieldset className="match-fieldset extracted-panel">
            <legend>Extracted from your notes</legend>
            <p className="hint">
              Check what was understood. Edit or remove anything that is wrong;
              values you typed in the form above take precedence.
            </p>

            {extracting && <p className="hint">Reading the notes…</p>}
            {extractError !== null && <p className="hint">{extractError}</p>}

            {extracted.length > 0 && (
              <table className="extracted-table">
                <caption className="hint">
                  Fields recognised in the notes, with their source text and
                  confidence.
                </caption>
                <thead>
                  <tr>
                    <th scope="col">Field</th>
                    <th scope="col">Value (editable)</th>
                    <th scope="col">Source</th>
                    <th scope="col">Confidence</th>
                    <th scope="col">Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {extracted.map((row) => (
                    <tr key={row.key}>
                      <th scope="row">{FIELD_LABELS[row.field]}</th>
                      <td>
                        <ExtractedEditor row={row} onChange={updateExtracted} />
                      </td>
                      <td>
                        <code>{sliceByteSpan(form.notes, row.span) || '—'}</code>
                      </td>
                      <td>{row.confidence.toFixed(2)}</td>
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
          </fieldset>
        )}

        {errors.length > 0 && (
          <div className="error" role="alert">
            <p>The profile could not be submitted:</p>
            <ul>
              {errors.map((message) => (
                <li key={message}>{message}</li>
              ))}
            </ul>
          </div>
        )}

        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}

        <button type="submit" className="match-submit" disabled={loading}>
          {loading ? 'Matching…' : 'Match trials'}
        </button>
      </form>

      <section className="share-profile" aria-labelledby={`${formId}-share`}>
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

      {response && (
        <div className="match-results">
          <p className="result-count" role="status" aria-live="polite">
            {loading
              ? 'Matching…'
              : `Showing ${total} matched trial${total === 1 ? '' : 's'} in ${response.took_ms} ms, at most ${MATCH_K} per group: ${response.likely_eligible.length} likely eligible, ${response.possibly_eligible.length} possibly eligible, ${response.likely_ineligible.length} likely ineligible.`}
          </p>

          <MatchGroup
            title="Likely eligible"
            tone="positive"
            entries={response.likely_eligible}
            wording={response.wording}
            safety={response.safety}
          />
          <MatchGroup
            title="Possibly eligible"
            tone="caution"
            entries={response.possibly_eligible}
            wording={response.wording}
            safety={response.safety}
          />
          <MatchGroup
            title="Likely ineligible"
            tone="negative"
            entries={response.likely_ineligible}
            wording={response.wording}
            safety={response.safety}
          />
        </div>
      )}
    </section>
  )
}
