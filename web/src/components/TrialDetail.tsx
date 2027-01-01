import { Fragment, useEffect, useId, useRef, useState } from 'react'
import type { KeyboardEvent, ReactNode } from 'react'
import { ApiError, getTrial, isAbortError, trialFhirUrl } from '../api'
import type { EligibleCriterion, TrialRecord } from '../api'
import type { ReferenceTerm } from '../lib/referenceTerms'
import {
  briefFromRecord,
  briefSentence,
  europePmcSearchUrl,
  europePmcUrl,
  formatAgeRange,
  formatDate,
  formatEnrollment,
  formatSex,
  formatStudyType,
  outcomeItems,
  pubmedSearchUrl,
  pubmedUrl,
  registryUrl,
} from '../lib/brief'
import type { OutcomeItem } from '../lib/brief'
import { formatKind } from '../lib/criteria'
import { describeApiError } from '../lib/errors'
import {
  MAX_PARSED_CRITERIA,
  buildEligibilitySegments,
} from '../lib/eligibility'
import type { EligibilitySegment } from '../lib/eligibility'
import { formatPhase } from '../lib/format'
import { referenceTermsInTexts } from '../lib/reference'
import { useReveal } from '../lib/reveal'
import { routeHref } from '../lib/router'
import { ChipList } from './ChipList'
import { CriteriaSchematic } from './CriteriaSchematic'
import { ReferencePanel } from './ReferencePanel'
import { StatusBadge } from './StatusBadge'
import { TermText } from './TermText'

interface TrialDetailProps {
  nctId: string
  onClose: () => void
}

/** A failed load, split so a missing record gets its own state. */
interface LoadFailure {
  message: string
  notFound: boolean
}

/** Characters of an outcome description shown before a disclosure. */
const DESCRIPTION_LIMIT = 180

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

/** Yes/no/missing for a boolean registry field. */
function formatHealthyVolunteers(
  value: boolean | null | undefined,
): string {
  if (value === true) return 'Yes'
  if (value === false) return 'No'
  return 'Not reported'
}

/** One labelled row of reference-term chips, shared by both key-term rows. */
function TermChipList({
  terms,
  label,
  selectedTermId,
  onSelectTerm,
}: {
  terms: readonly ReferenceTerm[]
  label: string
  selectedTermId?: string
  onSelectTerm: (term: ReferenceTerm, trigger: HTMLButtonElement) => void
}) {
  if (terms.length === 0) return null
  return (
    <div className="trial-reference-terms">
      <p className="mono-label trial-reference-terms__label">{label}</p>
      <ul className="trial-reference-terms__list" aria-label={label}>
        {terms.map((term) => {
          const selected = selectedTermId === term.id
          return (
            <li key={term.id}>
              <button
                type="button"
                className="term-chip"
                data-term={term.id}
                aria-label={`Open reference: ${term.label}`}
                aria-expanded={selected}
                aria-controls={selected ? 'reference-panel' : undefined}
                onClick={(event) => onSelectTerm(term, event.currentTarget)}
              >
                {term.label}
              </button>
            </li>
          )
        })}
      </ul>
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
 * The registered eligibility text with each parsed span numbered and mapped
 * to the list below.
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
  selectedTermId,
  onSelectTerm,
}: {
  text: string
  segments: EligibilitySegment[]
  criteria: EligibleCriterion[]
  selectedTermId?: string
  onSelectTerm: (term: ReferenceTerm, trigger: HTMLButtonElement) => void
}) {
  const parsed = criteria
  const parsedTerms = referenceTermsInTexts(
    parsed.map((criterion) => criterion.text),
  )
  // The key terms keep the underline at rest; every other term underlines on
  // hover/focus only.
  const keyTermIds = parsedTerms.map((term) => term.id)
  return (
    <div className="trial-eligibility">
      <CriteriaSchematic criteria={parsed} />
      {text !== '' && (
        <figure className="criteria-source">
          <figcaption className="mono-label">
            As registered · registry text
          </figcaption>
          <p className="hint criteria-source__hint">
            Hover or focus a term in this registry text to open the same cited
            reference definition.
          </p>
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
                <Fragment key={index}>
                  <TermText
                    text={segment.text}
                    onSelect={onSelectTerm}
                    activeId={selectedTermId}
                    emphasisIds={keyTermIds}
                  />
                </Fragment>
              ) : (
                <mark
                  key={index}
                  className="criterion-mark"
                  data-criterion={segment.criterion}
                >
                  <TermText
                    text={segment.text}
                    onSelect={onSelectTerm}
                    activeId={selectedTermId}
                    emphasisIds={keyTermIds}
                  />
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
        {parsed.length > 0 && (
          <p className="hint parsed-criteria__hint">
            Hover or focus a term to open its cited definition.
          </p>
        )}
        <TermChipList
          terms={parsedTerms}
          label="Key terms in these criteria"
          selectedTermId={selectedTermId}
          onSelectTerm={onSelectTerm}
        />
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
                  <p className="parsed-text">
                    <TermText
                      text={criterion.text}
                      onSelect={onSelectTerm}
                      activeId={selectedTermId}
                      emphasisIds={keyTermIds}
                    />
                  </p>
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

/** One outcome: measure, time frame and a description behind a disclosure. */
function OutcomeRow({ item }: { item: OutcomeItem }) {
  const long =
    item.description !== null && item.description.length > DESCRIPTION_LIMIT
  return (
    <li className="outcome-item">
      <p className="outcome-measure">{item.measure}</p>
      {item.timeFrame !== null && (
        <p className="outcome-frame">
          <span className="mono-label">Time frame</span> {item.timeFrame}
        </p>
      )}
      {item.description !== null &&
        (long ? (
          <details className="outcome-description">
            <summary>Description</summary>
            <p>{item.description}</p>
          </details>
        ) : (
          <p className="outcome-description">{item.description}</p>
        ))}
    </li>
  )
}

/** Modal dialog showing the full normalized record of one trial. */
export function TrialDetail({ nctId, onClose }: TrialDetailProps) {
  const [trial, setTrial] = useState<TrialRecord | null>(null)
  const [failure, setFailure] = useState<LoadFailure | null>(null)
  const [loading, setLoading] = useState(true)
  const [reloadKey, setReloadKey] = useState(0)
  const [selectedTerm, setSelectedTerm] = useState<ReferenceTerm | null>(null)
  const dialogRef = useRef<HTMLDivElement>(null)
  const closeRef = useRef<HTMLButtonElement>(null)
  const triggerRef = useRef<HTMLButtonElement | null>(null)
  const failureRef = useRef<HTMLDivElement>(null)
  const titleId = useId()

  // The criteria drawing mounts after the record arrives, so observe the
  // sheet again on every load state rather than only when it opens.
  useReveal([nctId, loading, failure])
  // The load-failure block replaces the skeleton in place; focus and reveal
  // it so a reader who opened a trial is not left on a blank-looking sheet.
  useEffect(() => {
    if (!failure) return
    const alert = failureRef.current
    if (!alert) return
    alert.focus({ preventScroll: true })
    alert.scrollIntoView?.({ block: 'center', behavior: 'auto' })
  }, [failure])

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
          message: describeApiError(caught),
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

  // A new record must not keep a definition open over text it does not belong
  // to, and the old trigger node is gone with the previous body.
  useEffect(() => {
    setSelectedTerm(null)
    triggerRef.current = null
  }, [nctId])

  function openTerm(term: ReferenceTerm, trigger: HTMLButtonElement) {
    triggerRef.current = trigger
    setSelectedTerm(term)
  }

  function closeTerm() {
    setSelectedTerm(null)
  }

  function restoreTermFocus() {
    const trigger = triggerRef.current
    if (trigger?.isConnected) {
      trigger.focus()
    } else {
      closeRef.current?.focus()
    }
  }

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
  const hasEligibility = Boolean(
    trial?.eligibility_text || criteria.length > 0,
  )
  const brief = trial
    ? trial.brief ?? briefFromRecord(trial)
    : null
  const sentence = brief ? briefSentence({ brief }) : ''
  const conditions = brief?.conditions ?? []
  const interventions = brief?.interventions ?? []
  const keyTerms = referenceTermsInTexts([
    ...conditions,
    ...interventions.map((intervention) => intervention.name),
  ])
  const interventionDetails = trial?.interventions ?? []
  const countries = brief?.countries ?? []
  const outcomes = trial ? outcomeItems(trial) : []
  const primaryOutcomes = outcomes.filter((item) => item.kind === 'primary')
  const secondaryOutcomes = outcomes.filter(
    (item) => item.kind === 'secondary',
  )
  const arms = trial?.arms ?? []
  // Identifiers only, and only digit PMIDs ever become links: a malformed
  // registry value must not be turned into a URL.
  const references = (trial?.references ?? []).filter(
    (
      reference,
    ): reference is { pmid: string; type?: string | null } =>
      typeof reference.pmid === 'string' && /^\d+$/.test(reference.pmid),
  )
  const parsedTotal =
    (brief?.criteria.inclusion ?? 0) + (brief?.criteria.exclusion ?? 0)
  const whereClauses = brief
    ? [
        brief.start_date
          ? `Started ${formatDate(brief.start_date, 'day')}`
          : '',
        brief.completion_date
          ? `Completed ${formatDate(brief.completion_date, 'day')}`
          : '',
        brief.last_update_date
          ? `Last updated ${formatDate(brief.last_update_date, 'day')}`
          : '',
      ].filter(Boolean)
    : []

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
            {trial && (
              <button
                type="button"
                className="secondary-button trial-sheet__print"
                onClick={() => window.print()}
              >
                Print
              </button>
            )}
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

        {selectedTerm && (
          <ReferencePanel
            term={selectedTerm}
            onClose={closeTerm}
            onSelectTerm={(term) => setSelectedTerm(term)}
            onReturnFocus={restoreTermFocus}
          />
        )}

        {loading && (
          <>
            <p role="status" className="modal-status">
              Loading trial {nctId}…
            </p>
            <DetailSkeleton />
          </>
        )}

        {failure && !failure.notFound && (
          <div
            ref={failureRef}
            role="alert"
            className="error trial-error"
            tabIndex={-1}
          >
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
          <div
            ref={failureRef}
            role="alert"
            className="trial-state"
            tabIndex={-1}
          >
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

        {trial && brief && (
          <div className="trial-sheet__body">
            <section
              className="trial-spec"
              aria-labelledby="trial-spec-heading"
            >
              <h3 id="trial-spec-heading" className="mono-label">
                At a glance
              </h3>
              {sentence !== '' && (
                <p className="trial-brief-sentence">{sentence}</p>
              )}
              {(conditions.length > 0 || interventions.length > 0) && (
                <div className="trial-brief-chips">
                  {conditions.length > 0 && (
                    <ChipList
                      items={conditions}
                      label="Conditions"
                      limit={12}
                    />
                  )}
                  {interventions.length > 0 && (
                    <ChipList
                      items={interventions.map(
                        (intervention) => intervention.name,
                      )}
                      label="Interventions"
                      limit={12}
                    />
                  )}
                </div>
              )}
              <TermChipList
                terms={keyTerms}
                label="Key terms"
                selectedTermId={selectedTerm?.id}
                onSelectTerm={openTerm}
              />
              <dl className="spec-table">
                <SpecRow label="NCT ID">{trial.nct_id}</SpecRow>
                {brief.status && (
                  <SpecRow label="Status" mono={false}>
                    <StatusBadge status={brief.status} />
                  </SpecRow>
                )}
                {brief.phase && (
                  <SpecRow label="Phase">{formatPhase(brief.phase)}</SpecRow>
                )}
                {brief.study_type && (
                  <SpecRow label="Study type">
                    {formatStudyType(brief.study_type)}
                  </SpecRow>
                )}
                {brief.enrollment !== null && (
                  <SpecRow label="Enrollment">
                    {formatEnrollment(brief.enrollment)}
                  </SpecRow>
                )}
                {brief.start_date && (
                  <SpecRow label="Start">
                    {formatDate(brief.start_date, 'day')}
                  </SpecRow>
                )}
                {brief.completion_date && (
                  <SpecRow label="Completion">
                    {formatDate(brief.completion_date, 'day')}
                  </SpecRow>
                )}
                {(brief.age_min_days !== null ||
                  brief.age_max_days !== null) && (
                  <SpecRow label="Age">
                    {formatAgeRange(brief.age_min_days, brief.age_max_days)}
                  </SpecRow>
                )}
                {brief.sex && (
                  <SpecRow label="Sex">{formatSex(brief.sex)}</SpecRow>
                )}
                {brief.healthy_volunteers !== null && (
                  <SpecRow label="Healthy volunteers">
                    {formatHealthyVolunteers(brief.healthy_volunteers)}
                  </SpecRow>
                )}
                {countries.length > 0 && (
                  <SpecRow label="Countries">{countries.join(', ')}</SpecRow>
                )}
                {brief.last_update_date && (
                  <SpecRow label="Last updated">
                    {formatDate(brief.last_update_date, 'day')}
                  </SpecRow>
                )}
                {trial.snapshot_date && (
                  <SpecRow label="Registry snapshot">
                    {formatDate(trial.snapshot_date, 'day')}
                  </SpecRow>
                )}
              </dl>
            </section>

            <div className="trial-content">
              {(conditions.length > 0 ||
                interventions.length > 0 ||
                arms.length > 0) && (
                <section
                  className="trial-section"
                  aria-labelledby="trial-studied-heading"
                >
                  <h3
                    id="trial-studied-heading"
                    className="trial-section-title"
                  >
                    What is being studied
                  </h3>
                  <dl className="trial-facts">
                    {conditions.length > 0 && (
                      <div className="trial-facts__item">
                        <dt>Conditions</dt>
                        <dd>{conditions.join(', ')}</dd>
                      </div>
                    )}
                    {interventions.length > 0 && (
                      <div className="trial-facts__item">
                        <dt>Interventions</dt>
                        <dd>
                          {interventions
                            .map((intervention) => intervention.name)
                            .join(', ')}
                        </dd>
                      </div>
                    )}
                    {arms.length > 0 && (
                      <div className="trial-facts__item">
                        <dt>Arms</dt>
                        <dd>
                          {arms.length}{' '}
                          {arms.length === 1 ? 'registered arm' : 'registered arms'}
                        </dd>
                      </div>
                    )}
                  </dl>
                </section>
              )}

              <section
                className="trial-section eligibility-panel"
                aria-labelledby="trial-eligibility-heading"
              >
                <h3
                  id="trial-eligibility-heading"
                  className="trial-section-title"
                >
                  Who can join
                </h3>
                <dl className="trial-facts">
                  <div className="trial-facts__item">
                    <dt>Age</dt>
                    <dd>
                      {formatAgeRange(
                        brief.age_min_days,
                        brief.age_max_days,
                      )}
                    </dd>
                  </div>
                  <div className="trial-facts__item">
                    <dt>Sex</dt>
                    <dd>{formatSex(brief.sex)}</dd>
                  </div>
                  <div className="trial-facts__item">
                    <dt>Healthy volunteers</dt>
                    <dd>
                      {formatHealthyVolunteers(brief.healthy_volunteers)}
                    </dd>
                  </div>
                  <div className="trial-facts__item">
                    <dt>Parsed criteria</dt>
                    <dd>
                      {parsedTotal} ({brief.criteria.inclusion} inclusion,{' '}
                      {brief.criteria.exclusion} exclusion)
                      {brief.criteria.low_confidence > 0
                        ? `; ${brief.criteria.low_confidence} low confidence`
                        : ''}
                    </dd>
                  </div>
                </dl>
                {hasEligibility ? (
                  <>
                    <p className="trial-section-note">
                      {trial.eligibility_text
                        ? 'The registered text is the source of truth. Parsed spans are numbered; the list is the parser\'s reading of the same text.'
                        : 'The registry record carries no eligibility text; only the parsed criteria are available.'}
                    </p>
                    <EligibilitySchematic
                      text={trial.eligibility_text ?? ''}
                      segments={segments}
                      criteria={criteria}
                      selectedTermId={selectedTerm?.id}
                      onSelectTerm={openTerm}
                    />
                  </>
                ) : (
                  <p className="hint">
                    This record carries no eligibility text and no parsed
                    criteria.
                  </p>
                )}
              </section>

              {outcomes.length > 0 && (
                <section
                  className="trial-section"
                  aria-labelledby="trial-outcomes-heading"
                >
                  <h3
                    id="trial-outcomes-heading"
                    className="trial-section-title"
                  >
                    What is measured
                  </h3>
                  {primaryOutcomes.length > 0 && (
                    <div className="outcome-group">
                      <h4 className="mono-label outcome-group__title">
                        Primary outcomes ({primaryOutcomes.length})
                      </h4>
                      <ul className="outcome-list" aria-label="Primary outcomes">
                        {primaryOutcomes.map((item, index) => (
                          <OutcomeRow
                            key={`${item.measure}-${index}`}
                            item={item}
                          />
                        ))}
                      </ul>
                    </div>
                  )}
                  {secondaryOutcomes.length > 0 && (
                    <div className="outcome-group">
                      <h4 className="mono-label outcome-group__title">
                        Secondary outcomes ({secondaryOutcomes.length})
                      </h4>
                      <ul
                        className="outcome-list"
                        aria-label="Secondary outcomes"
                      >
                        {secondaryOutcomes.map((item, index) => (
                          <OutcomeRow
                            key={`${item.measure}-${index}`}
                            item={item}
                          />
                        ))}
                      </ul>
                    </div>
                  )}
                </section>
              )}

              {(countries.length > 0 || whereClauses.length > 0) && (
                <section
                  className="trial-section"
                  aria-labelledby="trial-where-heading"
                >
                  <h3
                    id="trial-where-heading"
                    className="trial-section-title"
                  >
                    Where and when
                  </h3>
                  {countries.length > 0 && (
                    <ChipList
                      items={countries}
                      label="Countries"
                      limit={12}
                    />
                  )}
                  {whereClauses.length > 0 && (
                    <p className="trial-where">
                      {whereClauses.join(' · ')}
                    </p>
                  )}
                </section>
              )}

              {trial.summary && (
                <section
                  className="trial-prose"
                  aria-labelledby="trial-summary-heading"
                >
                  <h3
                    id="trial-summary-heading"
                    className="trial-section-title"
                  >
                    Registry summary
                  </h3>
                  <p>{trial.summary}</p>
                </section>
              )}

              {trial.description &&
                trial.description !== trial.summary && (
                  <section
                    className="trial-prose"
                    aria-labelledby="trial-description-heading"
                  >
                    <h3
                      id="trial-description-heading"
                      className="trial-section-title"
                    >
                      Full registry description
                    </h3>
                    <details className="trial-disclosure">
                      <summary>Read the full description</summary>
                      <p>{trial.description}</p>
                    </details>
                  </section>
                )}

              {(interventionDetails.length > 0 ||
                interventions.length > 0 ||
                arms.length > 0) && (
                <section
                  className="trial-section"
                  aria-labelledby="trial-interventions-heading"
                >
                  <h3
                    id="trial-interventions-heading"
                    className="trial-section-title"
                  >
                    Interventions and arms
                  </h3>
                  {interventionDetails.length > 0 ? (
                    <div className="trial-subsection">
                      <h4 className="mono-label trial-subheading">
                        Interventions
                      </h4>
                      <ul className="trial-interventions">
                        {interventionDetails.map((intervention, index) => (
                          <li key={`${intervention.name ?? 'intervention'}-${index}`}>
                            <span className="trial-intervention__type">
                              {intervention.type ?? 'Intervention'}
                            </span>{' '}
                            {intervention.name ?? 'Untitled intervention'}
                            {intervention.description && (
                              <p className="trial-intervention__description">
                                {intervention.description}
                              </p>
                            )}
                          </li>
                        ))}
                      </ul>
                    </div>
                  ) : (
                    interventions.length > 0 && (
                      <div className="trial-subsection">
                        <h4 className="mono-label trial-subheading">
                          Interventions
                        </h4>
                        <ul className="trial-interventions">
                          {interventions.map((intervention) => (
                            <li key={`${intervention.type ?? ''}-${intervention.name}`}>
                              <span className="trial-intervention__type">
                                {intervention.type ?? 'Intervention'}
                              </span>{' '}
                              {intervention.name}
                            </li>
                          ))}
                        </ul>
                      </div>
                    )
                  )}
                  {arms.length > 0 && (
                    <div className="trial-subsection">
                      <h4 className="mono-label trial-subheading">Arms</h4>
                      <ul className="trial-arms">
                        {arms.map((arm, index) => (
                          <li key={`${arm.label ?? 'arm'}-${index}`}>
                            <p className="trial-arm__head">
                              <span className="mono-label">
                                {arm.type ?? 'Arm'}
                              </span>{' '}
                              {arm.label ?? `Arm ${index + 1}`}
                            </p>
                            {arm.description && <p>{arm.description}</p>}
                            {arm.intervention_names &&
                              arm.intervention_names.length > 0 && (
                                <p className="hint">
                                  Interventions:{' '}
                                  {arm.intervention_names.join(', ')}
                                </p>
                              )}
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </section>
              )}

              <section
                className="trial-section"
                aria-labelledby="trial-evidence-heading"
              >
                <h3
                  id="trial-evidence-heading"
                  className="trial-section-title"
                >
                  Publications linked to this trial
                </h3>
                <p className="trial-section-note">
                  Identifiers from the registry record — read publications at
                  the source. A linked publication is not a statement that it
                  reports this trial&apos;s results.
                  {trial.snapshot_date &&
                    ` Registry snapshot ${formatDate(trial.snapshot_date, 'day')}.`}
                </p>
                {references.length > 0 ? (
                  <ul className="trial-interventions">
                    {references.map((reference, index) => (
                      <li key={`${reference.pmid}-${index}`}>
                        <a
                          href={pubmedUrl(reference.pmid)}
                          target="_blank"
                          rel="noreferrer noopener"
                        >
                          PMID {reference.pmid}
                        </a>
                        {reference.type?.trim() && (
                          <>
                            {' '}
                            <span className="trial-intervention__type">
                              {reference.type.trim()}
                            </span>
                          </>
                        )}{' '}
                        ·{' '}
                        <a
                          href={europePmcUrl(reference.pmid)}
                          target="_blank"
                          rel="noreferrer noopener"
                        >
                          Europe PMC
                        </a>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <>
                    <p className="hint">
                      No publications are linked in the registry record.
                    </p>
                    <p>
                      Search for this trial:{' '}
                      <a
                        href={pubmedSearchUrl(trial.nct_id)}
                        target="_blank"
                        rel="noreferrer noopener"
                      >
                        Search PubMed for {trial.nct_id}
                      </a>{' '}
                      ·{' '}
                      <a
                        href={europePmcSearchUrl(trial.nct_id)}
                        target="_blank"
                        rel="noreferrer noopener"
                      >
                        Search Europe PMC for {trial.nct_id}
                      </a>
                    </p>
                  </>
                )}
              </section>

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
                  <p className="trial-registry__note">
                    If the registry shows a 403, wait a minute and retry; it
                    rate-limits automated traffic. The NCT ID above is the
                    reliable lookup.
                  </p>
                  <a
                    className="trial-registry__link trial-fhir__link"
                    href={trialFhirUrl(trial.nct_id)}
                    target="_blank"
                    rel="noreferrer noopener"
                    title="FHIR R4 ResearchStudy JSON"
                  >
                    FHIR R4 ResearchStudy export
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
