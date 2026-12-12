import { Fragment, useEffect, useId, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'
import { ApiError, getTrial, isAbortError } from '../api'
import type { EligibleCriterion, TrialRecord } from '../api'
import { formatKind } from '../lib/criteria'
import {
  MAX_PARSED_CRITERIA,
  buildEligibilitySegments,
} from '../lib/eligibility'
import type { EligibilitySegment } from '../lib/eligibility'
import { formatAge, formatPhase, formatSex } from '../lib/format'
import { useReveal } from '../lib/reveal'
import { routeHref } from '../lib/router'
import { CriteriaSchematic } from './CriteriaSchematic'
import { StatusBadge } from './StatusBadge'

interface TrialDetailProps {
  nctId: string
  onClose: () => void
}

/** A failed load, split so a missing record gets its own state. */
interface LoadFailure {
  message: string
  notFound: boolean
}

/** Registry URL of a trial. */
function registryUrl(nctId: string): string {
  return `https://clinicaltrials.gov/study/${encodeURIComponent(nctId)}`
}

/**
 * Renders the registry age range as one phrase, or `null` when the record
 * carries neither bound. The API stores ages in days.
 */
function formatAgeRange(
  min: number | null | undefined,
  max: number | null | undefined,
): string | null {
  const hasMin = min !== null && min !== undefined
  const hasMax = max !== null && max !== undefined
  if (!hasMin && !hasMax) return null
  if (hasMin && !hasMax) return `${formatAge(min)} and older`
  if (!hasMin && hasMax) return `Up to ${formatAge(max)}`
  return `${formatAge(min)} to ${formatAge(max)}`
}

/** One key/value row of the specification column. */
function SpecRow({
  label,
  children,
  mono = true,
}: {
  label: string
  children: ReactNode
  mono?: boolean
}) {
  return (
    <div className="spec-row">
      <dt>{label}</dt>
      <dd className={mono ? 'spec-value spec-value--mono' : 'spec-value'}>
        {children}
      </dd>
    </div>
  )
}

/** Geometry of the two-column sheet while the record is in flight. */
function DetailSkeleton() {
  const rows = ['id', 'status', 'phase', 'type', 'enrollment', 'age']
  return (
    <div className="trial-skeleton" aria-hidden="true">
      <div className="trial-skeleton__spec">
        {rows.map((row, index) => (
          <div className="trial-skeleton__row" key={`${row}-${index}`}>
            <span className="skeleton-bar skeleton-bar--label" />
            <span className="skeleton-bar skeleton-bar--value" />
          </div>
        ))}
      </div>
      <div className="trial-skeleton__body">
        <span className="skeleton-bar skeleton-bar--heading" />
        <span className="skeleton-bar skeleton-bar--line" />
        <span className="skeleton-bar skeleton-bar--line" />
        <span className="skeleton-bar skeleton-bar--short" />
        <span className="skeleton-bar skeleton-bar--pane" />
        <span className="skeleton-bar skeleton-bar--line" />
        <span className="skeleton-bar skeleton-bar--line" />
      </div>
    </div>
  )
}

/**
 * The registered eligibility text with each parsed span underlined and
 * numbered, then the numbered list of the same criteria.
 *
 * The registered text is the source of truth: every character of it is
 * rendered, the parsed spans are marked, and the unparsed remainder stays
 * plain. Numbers come from the server order (1-based) and are capped, so the
 * underline and the list row always agree.
 */
function EligibilitySchematic({
  text,
  segments,
  criteria,
}: {
  text: string
  segments: EligibilitySegment[]
  criteria: EligibleCriterion[]
}) {
  const parsed = criteria
  return (
    <div className="trial-eligibility">
      <CriteriaSchematic criteria={parsed} />
      {text !== '' && (
        <figure className="criteria-source">
          <figcaption className="mono-label">
            As registered · registry text
          </figcaption>
          {/* A scrollable region needs keyboard access: 24rem of registry text
              is taller than a phone viewport, so the pre takes focus and
              scrolls with the arrow keys (axe scrollable-region-focusable). */}
          <pre
            className="eligibility-text"
            tabIndex={0}
            role="region"
            aria-label="Eligibility criteria text, scrollable"
          >
            {segments.map((segment, index) =>
              segment.criterion === null ? (
                <Fragment key={index}>{segment.text}</Fragment>
              ) : (
                <mark
                  key={index}
                  className="criterion-mark"
                  data-criterion={segment.criterion}
                >
                  {segment.text}
                  <sup className="criterion-marker" aria-hidden="true">
                    {String(segment.criterion).padStart(2, '0')}
                  </sup>
                </mark>
              ),
            )}
          </pre>
        </figure>
      )}

      <div className="parsed-criteria">
        <h4 id="parsed-criteria-heading" className="trial-section-title">
          Parsed criteria ({parsed.length})
        </h4>
        {parsed.length === 0 ? (
          <p className="hint">No criteria were parsed for this trial.</p>
        ) : (
          <ol
            className="parsed-list"
            aria-labelledby="parsed-criteria-heading"
          >
            {parsed.map((criterion, index) => (
              <li key={`${criterion.id}-${index}`} className="parsed-item">
                <span className="parsed-index" aria-hidden="true">
                  {String(index + 1).padStart(2, '0')}
                </span>
                <div className="parsed-body">
                  <p className="parsed-head">
                    <span className="kind-badge">
                      {formatKind(criterion.kind)}
                    </span>
                    <span
                      className={`polarity-badge polarity-badge--${criterion.polarity}`}
                    >
                      {criterion.polarity === 'exclusion'
                        ? 'Exclusion'
                        : 'Inclusion'}
                    </span>
                    <span className="confidence-chip">
                      confidence {criterion.confidence.toFixed(2)}
                    </span>
                  </p>
                  <p className="parsed-text">{criterion.text}</p>
                </div>
              </li>
            ))}
          </ol>
        )}
      </div>

      <div className="criteria-legend">
        <h4 className="mono-label criteria-legend__title">Legend</h4>
        <dl className="criteria-legend__list">
          <div className="criteria-legend__item">
            <dt>Numbered underline</dt>
            <dd>
              <span className="criteria-legend__sample" aria-hidden="true">
                01
              </span>
              Underlined text in the registry entry is one parsed criterion;
              its number is the row in the list above. Unmarked text was not
              parsed.
            </dd>
          </div>
          <div className="criteria-legend__item">
            <dt>Polarity</dt>
            <dd>
              <span
                className="polarity-badge polarity-badge--inclusion"
                aria-hidden="true"
              >
                Inclusion
              </span>{' '}
              <span
                className="polarity-badge polarity-badge--exclusion"
                aria-hidden="true"
              >
                Exclusion
              </span>{' '}
              Inclusion criteria admit participants; exclusion criteria rule
              them out.
            </dd>
          </div>
          <div className="criteria-legend__item">
            <dt>Confidence</dt>
            <dd>
              <span className="confidence-chip" aria-hidden="true">
                0.00-1.00
              </span>{' '}
              Parser confidence in the extraction, not a measure of clinical
              importance.
            </dd>
          </div>
        </dl>
      </div>
    </div>
  )
}

/** Modal dialog showing the full normalized record of one trial. */
export function TrialDetail({ nctId, onClose }: TrialDetailProps) {
  const [trial, setTrial] = useState<TrialRecord | null>(null)
  const [failure, setFailure] = useState<LoadFailure | null>(null)
  const [loading, setLoading] = useState(true)
  const [reloadKey, setReloadKey] = useState(0)
  const dialogRef = useRef<HTMLDivElement>(null)
  const closeRef = useRef<HTMLButtonElement>(null)
  const titleId = useId()

  // The criteria drawing mounts after the record arrives, so observe the
  // sheet again on every load state rather than only when it opens.
  useReveal([nctId, loading, failure])

  useEffect(() => {
    const controller = new AbortController()
    setLoading(true)
    setFailure(null)
    setTrial(null)
    getTrial(nctId, controller.signal)
      .then((record) => setTrial(record))
      .catch((caught: unknown) => {
        if (isAbortError(caught)) return
        setFailure({
          message:
            caught instanceof Error ? caught.message : 'Could not load trial',
          notFound: caught instanceof ApiError && caught.status === 404,
        })
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false)
      })
    return () => controller.abort()
  }, [nctId, reloadKey])

  useEffect(() => {
    const previouslyFocused = document.activeElement as HTMLElement | null
    closeRef.current?.focus()
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    return () => {
      document.body.style.overflow = previousOverflow
      // Restore focus to the trigger; if it is gone, fall back to main so
      // focus never lands on <body>.
      if (previouslyFocused?.isConnected) {
        previouslyFocused.focus()
      } else {
        document.getElementById('main')?.focus()
      }
    }
  }, [])

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape') {
      event.stopPropagation()
      onClose()
      return
    }
    if (event.key !== 'Tab') return
    const dialog = dialogRef.current
    if (!dialog) return
    const focusable = Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), summary, input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    )
    if (focusable.length === 0) return
    const first = focusable[0]
    const last = focusable[focusable.length - 1]
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault()
      first.focus()
    }
  }

  const title = trial?.brief_title ?? trial?.official_title ?? `Trial ${nctId}`
  const criteria = (trial?.eligible_criteria ?? []).slice(
    0,
    MAX_PARSED_CRITERIA,
  )
  const segments = buildEligibilitySegments(
    trial?.eligibility_text ?? '',
    trial?.eligible_criteria ?? [],
  )
  const ageRange = formatAgeRange(trial?.min_age, trial?.max_age)
  const hasEligibility = Boolean(
    trial?.eligibility_text || criteria.length > 0,
  )

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        ref={dialogRef}
        className="modal trial-sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-busy={loading}
        onKeyDown={handleKeyDown}
      >
        <div className="trial-sheet__header">
          <p className="mono-label trial-sheet__kicker">
            Trial record · ClinicalTrials.gov
          </p>
          <div className="trial-sheet__title-row">
            <h2 id={titleId} className="trial-sheet__title">
              {title}
            </h2>
            <button
              ref={closeRef}
              type="button"
              className="icon-button trial-sheet__close"
              onClick={onClose}
              aria-label="Close trial details"
            >
              ✕
            </button>
          </div>
        </div>

        {loading && (
          <>
            <p role="status" className="modal-status">
              Loading trial {nctId}…
            </p>
            <DetailSkeleton />
          </>
        )}

        {failure && !failure.notFound && (
          <div role="alert" className="error trial-error">
            <p className="mono-label">Request failed</p>
            <p>{failure.message}</p>
            <button
              type="button"
              onClick={() => setReloadKey((key) => key + 1)}
            >
              Try again
            </button>
          </div>
        )}

        {failure && failure.notFound && (
          <div role="alert" className="trial-state">
            <p className="mono-label trial-state__kicker">Record not found</p>
            <p className="trial-state__message">
              There is no trial record for {nctId} in this index.
            </p>
            <p className="trial-state__detail">{failure.message}</p>
            <div className="trial-state__actions">
              <a
                className="trial-state__back"
                href={routeHref('search')}
                onClick={onClose}
              >
                Return to results
              </a>
              <button
                type="button"
                onClick={() => setReloadKey((key) => key + 1)}
              >
                Try again
              </button>
            </div>
          </div>
        )}

        {trial && (
          <div className="trial-sheet__body">
            <section
              className="trial-spec"
              aria-labelledby="trial-spec-heading"
            >
              <h3 id="trial-spec-heading" className="mono-label">
                Specification
              </h3>
              <dl className="spec-table">
                <SpecRow label="NCT ID">{trial.nct_id}</SpecRow>
                {trial.status && (
                  <SpecRow label="Status" mono={false}>
                    <StatusBadge status={trial.status} />
                  </SpecRow>
                )}
                {trial.phase && (
                  <SpecRow label="Phase">{formatPhase(trial.phase)}</SpecRow>
                )}
                {trial.study_type && (
                  <SpecRow label="Study type">{trial.study_type}</SpecRow>
                )}
                {trial.enrollment !== undefined && (
                  <SpecRow label="Enrollment">
                    {trial.enrollment.toLocaleString()}
                  </SpecRow>
                )}
                {ageRange && <SpecRow label="Age">{ageRange}</SpecRow>}
                {trial.sex && (
                  <SpecRow label="Sex">{formatSex(trial.sex)}</SpecRow>
                )}
                {trial.conditions && trial.conditions.length > 0 && (
                  <SpecRow label="Conditions">
                    {trial.conditions.join(', ')}
                  </SpecRow>
                )}
                {trial.countries && trial.countries.length > 0 && (
                  <SpecRow label="Countries">
                    {trial.countries.join(', ')}
                  </SpecRow>
                )}
                {trial.last_update_date && (
                  <SpecRow label="Last updated">
                    {trial.last_update_date}
                  </SpecRow>
                )}
                {trial.snapshot_date && (
                  <SpecRow label="Registry snapshot">
                    {trial.snapshot_date}
                  </SpecRow>
                )}
              </dl>
            </section>

            <div className="trial-content">
              {trial.summary && (
                <section
                  className="trial-prose"
                  aria-labelledby="trial-summary-heading"
                >
                  <h3 id="trial-summary-heading" className="trial-section-title">
                    Summary
                  </h3>
                  <p>{trial.summary}</p>
                </section>
              )}

              {trial.description && trial.description !== trial.summary && (
                <section
                  className="trial-prose"
                  aria-labelledby="trial-description-heading"
                >
                  <h3
                    id="trial-description-heading"
                    className="trial-section-title"
                  >
                    Description
                  </h3>
                  <p>{trial.description}</p>
                </section>
              )}

              {hasEligibility && (
                <section
                  className="eligibility-panel"
                  aria-labelledby="trial-eligibility-heading"
                >
                  <h3
                    id="trial-eligibility-heading"
                    className="trial-section-title"
                  >
                    Eligibility criteria
                  </h3>
                  <p className="trial-section-note">
                    {trial.eligibility_text
                      ? 'The registered text is the source of truth. Parsed spans are underlined and numbered; the list is the parser\'s reading of the same text.'
                      : 'The registry record carries no eligibility text; only the parsed criteria are available.'}
                  </p>
                  <EligibilitySchematic
                    text={trial.eligibility_text ?? ''}
                    segments={segments}
                    criteria={criteria}
                  />
                </section>
              )}

              {trial.interventions && trial.interventions.length > 0 && (
                <section
                  className="trial-prose"
                  aria-labelledby="trial-interventions-heading"
                >
                  <h3
                    id="trial-interventions-heading"
                    className="trial-section-title"
                  >
                    Interventions
                  </h3>
                  <ul className="trial-interventions">
                    {trial.interventions.map((intervention, index) => (
                      <li key={`${intervention.name ?? 'intervention'}-${index}`}>
                        {[intervention.type, intervention.name]
                          .filter(Boolean)
                          .join(': ')}
                      </li>
                    ))}
                  </ul>
                </section>
              )}

              <div className="trial-footer">
                <div className="trial-registry">
                  <p className="mono-label trial-registry__kicker">
                    Official registry entry
                  </p>
                  <a
                    className="trial-registry__link"
                    href={registryUrl(trial.nct_id)}
                    target="_blank"
                    rel="noreferrer noopener"
                  >
                    View on ClinicalTrials.gov
                  </a>
                </div>
                <p className="trial-safety">
                  The official registry entry and the trial contact are the
                  authority for any trial.{' '}
                  {trial.safety ??
                    'This project is not a medical device and gives no medical advice.'}
                </p>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}
