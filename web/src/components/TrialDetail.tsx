import { Fragment, useEffect, useId, useRef, useState } from 'react'
import type { KeyboardEvent } from 'react'
import { getTrial, isAbortError } from '../api'
import type { TrialRecord } from '../api'
import { formatKind } from '../lib/criteria'
import {
  MAX_PARSED_CRITERIA,
  buildEligibilitySegments,
} from '../lib/eligibility'
import { formatAge, formatPhase, formatSex } from '../lib/format'
import { StatusBadge } from './StatusBadge'

interface TrialDetailProps {
  nctId: string
  onClose: () => void
}

/** Registry URL of a trial. */
function registryUrl(nctId: string): string {
  return `https://clinicaltrials.gov/study/${encodeURIComponent(nctId)}`
}

/** Modal dialog showing the full normalized record of one trial. */
export function TrialDetail({ nctId, onClose }: TrialDetailProps) {
  const [trial, setTrial] = useState<TrialRecord | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [reloadKey, setReloadKey] = useState(0)
  const dialogRef = useRef<HTMLDivElement>(null)
  const closeRef = useRef<HTMLButtonElement>(null)
  const titleId = useId()

  useEffect(() => {
    const controller = new AbortController()
    setLoading(true)
    setError(null)
    setTrial(null)
    getTrial(nctId, controller.signal)
      .then((record) => setTrial(record))
      .catch((caught: unknown) => {
        if (isAbortError(caught)) return
        setError(caught instanceof Error ? caught.message : 'Could not load trial')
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

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        ref={dialogRef}
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-busy={loading}
        onKeyDown={handleKeyDown}
      >
        <div className="modal-header">
          <h2 id={titleId}>{title}</h2>
          <button
            ref={closeRef}
            type="button"
            className="icon-button"
            onClick={onClose}
            aria-label="Close trial details"
          >
            ✕
          </button>
        </div>

        {loading && (
          <p role="status" className="modal-status">
            Loading trial {nctId}…
          </p>
        )}

        {error && (
          <div role="alert" className="error">
            <p>{error}</p>
            <button type="button" onClick={() => setReloadKey((key) => key + 1)}>
              Try again
            </button>
          </div>
        )}

        {trial && (
          <div className="trial-body">
            <p className="result-meta">
              <span className="nct-id">{trial.nct_id}</span>
              <StatusBadge status={trial.status} />
              <span className="phase">Phase: {formatPhase(trial.phase)}</span>
            </p>

            <dl className="trial-facts">
              {trial.conditions && trial.conditions.length > 0 && (
                <div>
                  <dt>Conditions</dt>
                  <dd>{trial.conditions.join(', ')}</dd>
                </div>
              )}
              {trial.countries && trial.countries.length > 0 && (
                <div>
                  <dt>Countries</dt>
                  <dd>{trial.countries.join(', ')}</dd>
                </div>
              )}
              <div>
                <dt>Age</dt>
                <dd>
                  {trial.max_age === null || trial.max_age === undefined
                    ? `${trial.min_age === null || trial.min_age === undefined ? 'No minimum' : formatAge(trial.min_age)} and older`
                    : `${formatAge(trial.min_age)} to ${formatAge(trial.max_age)}`}
                </dd>
              </div>
              <div>
                <dt>Sex</dt>
                <dd>{formatSex(trial.sex)}</dd>
              </div>
              {trial.study_type && (
                <div>
                  <dt>Study type</dt>
                  <dd>{trial.study_type}</dd>
                </div>
              )}
              {trial.enrollment !== undefined && (
                <div>
                  <dt>Enrollment</dt>
                  <dd>{trial.enrollment.toLocaleString()}</dd>
                </div>
              )}
              {trial.last_update_date && (
                <div>
                  <dt>Last updated</dt>
                  <dd>{trial.last_update_date}</dd>
                </div>
              )}
              {trial.snapshot_date && (
                <div>
                  <dt>Registry snapshot</dt>
                  <dd>{trial.snapshot_date}</dd>
                </div>
              )}
            </dl>

            {trial.summary && (
              <section aria-labelledby="trial-summary-heading">
                <h3 id="trial-summary-heading">Summary</h3>
                <p>{trial.summary}</p>
              </section>
            )}

            {(trial.eligibility_text || criteria.length > 0) && (
              <section
                className="eligibility-panel"
                aria-labelledby="trial-eligibility-heading"
              >
                <h3 id="trial-eligibility-heading">Eligibility criteria</h3>
                <div className="eligibility-split">
                  {trial.eligibility_text && (
                    <details className="eligibility" open>
                      <summary>As registered</summary>
                      <pre className="eligibility-text">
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
                              <sup
                                className="criterion-marker"
                                aria-hidden="true"
                              >
                                {segment.criterion}
                              </sup>
                            </mark>
                          ),
                        )}
                      </pre>
                    </details>
                  )}

                  <div className="parsed-criteria">
                    <h4 id="parsed-criteria-heading">
                      Parsed criteria ({criteria.length})
                    </h4>
                    {criteria.length === 0 ? (
                      <p className="hint">
                        No criteria were parsed for this trial.
                      </p>
                    ) : (
                      <ol
                        className="parsed-list"
                        aria-labelledby="parsed-criteria-heading"
                      >
                        {criteria.map((criterion, index) => (
                          <li
                            key={`${criterion.id}-${index}`}
                            className="parsed-item"
                          >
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
                          </li>
                        ))}
                      </ol>
                    )}
                  </div>
                </div>
              </section>
            )}

            {trial.interventions && trial.interventions.length > 0 && (
              <section aria-labelledby="trial-interventions-heading">
                <h3 id="trial-interventions-heading">Interventions</h3>
                <ul>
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

            <p className="trial-footer">
              The official registry entry and the trial contact are the
              authority for any trial.{' '}
              <a href={registryUrl(trial.nct_id)} target="_blank" rel="noreferrer noopener">
                View on ClinicalTrials.gov
              </a>
              . This project is not a medical device and gives no medical
              advice.
            </p>
          </div>
        )}
      </div>
    </div>
  )
}
