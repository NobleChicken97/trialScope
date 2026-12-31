import { useId } from 'react'
import type { SearchResult } from '../api'
import {
  formatAgeRange,
  formatDate,
  formatEnrollment,
  formatSex,
  formatStudyType,
  registryUrl,
} from '../lib/brief'
import { formatPhase, formatStatus } from '../lib/format'
import { StatusBadge } from './StatusBadge'

/** One labelled fact in a comparison, as plain text for screen and print. */
export interface CompareFact {
  label: string
  value: string
}

/** Joins registry names, or reads `Not reported` when the record has none. */
function joined(values: string[]): string {
  const kept = values.map((value) => value.trim()).filter((value) => value !== '')
  return kept.length > 0 ? kept.join(', ') : 'Not reported'
}

/** Phase as the cards show it: a missing phase is unreported, `NA` is not
 *  applicable. */
function phaseValue(result: SearchResult): string {
  const phase = result.brief?.phase ?? result.phase
  if (!phase || phase.trim() === '') return 'Not reported'
  return formatPhase(phase)
}

/** Yes/no/missing for the healthy-volunteers flag, as on the trial sheet. */
function healthyValue(value: boolean | null | undefined): string {
  if (value === true) return 'Yes'
  if (value === false) return 'No'
  return 'Not reported'
}

/**
 * The comparison facts for one trial, in display order.
 *
 * Brief fields drive every row when a brief is present; without one the
 * result-level fields fill status, phase and conditions and the rest read
 * `Not reported`, matching the result cards. The criteria row reports the
 * parser's counts only: it states how many parsed criteria fall in each
 * bucket and never judges eligibility.
 */
// Shared with PrintableComparison so screen and print state identical
// facts; this file is a page subtree, not a fast-refresh boundary leaf.
// eslint-disable-next-line react-refresh/only-export-components
export function compareFacts(result: SearchResult): CompareFact[] {
  const brief = result.brief ?? null
  const conditions =
    brief && brief.conditions.length > 0 ? brief.conditions : result.conditions
  const interventions = (brief?.interventions ?? []).map(
    (intervention) => intervention.name,
  )
  const criteria = brief?.criteria
  return [
    { label: 'Status', value: formatStatus(brief?.status ?? result.status) },
    { label: 'Phase', value: phaseValue(result) },
    {
      label: 'Study type',
      value: brief ? formatStudyType(brief.study_type) : 'Not reported',
    },
    { label: 'Conditions', value: joined(conditions) },
    { label: 'Interventions', value: joined(interventions) },
    {
      label: 'Enrollment',
      value: brief ? formatEnrollment(brief.enrollment) : 'Not reported',
    },
    { label: 'Start', value: formatDate(brief?.start_date, 'month') },
    { label: 'Completion', value: formatDate(brief?.completion_date, 'month') },
    { label: 'Last update', value: formatDate(brief?.last_update_date, 'day') },
    { label: 'Countries', value: joined(brief?.countries ?? []) },
    {
      label: 'Age',
      value: brief
        ? formatAgeRange(brief.age_min_days, brief.age_max_days)
        : 'Not reported',
    },
    { label: 'Sex', value: brief ? formatSex(brief.sex) : 'Not reported' },
    { label: 'Healthy volunteers', value: healthyValue(brief?.healthy_volunteers) },
    {
      label: 'Parsed criteria (parser counts)',
      value: criteria
        ? `${criteria.inclusion} inclusion · ${criteria.exclusion} exclusion · ${criteria.low_confidence} low confidence`
        : 'Not reported',
    },
    { label: 'Primary outcomes', value: joined(brief?.primary_outcomes ?? []) },
  ]
}

interface TrialComparisonProps {
  /** The selected trials available in the current results, in pick order. */
  results: SearchResult[]
  /** Opens the trial detail view for an NCT id. */
  onOpenTrial: (nctId: string) => void
  /** Returns to the result list. */
  onBack: () => void
}

/**
 * The screen comparison: a transposed table, facts down the side and one
 * column per selected trial.
 *
 * It states brief facts side by side and nothing more: no score, no
 * ranking, no winner highlighting and no eligibility judgement, so a reader
 * compares the records themselves. Each trial column keeps the
 * `View trial brief` action; the print-only subtree beside this table
 * (`PrintableComparison`) carries the same facts to paper.
 */
export function TrialComparison({
  results,
  onOpenTrial,
  onBack,
}: TrialComparisonProps) {
  const titleId = useId()
  const allFacts = results.map(compareFacts)
  const labels = (allFacts[0] ?? []).map((fact) => fact.label)

  return (
    <section className="trial-compare" aria-labelledby={titleId}>
      <h2 id={titleId} className="trial-compare__title">
        Compare trials
      </h2>
      <div className="trial-compare__actions">
        <button type="button" className="export-button" onClick={onBack}>
          Back to results
        </button>
        <button
          type="button"
          className="export-button"
          onClick={() => window.print()}
        >
          Print comparison
        </button>
      </div>
      <div
        className="trial-compare__scroll"
        role="region"
        aria-label="Trial comparison"
        tabIndex={0}
      >
        <table className="trial-compare__table">
          <caption className="visually-hidden">
            Comparison of the selected trials
          </caption>
          <thead>
            <tr>
              <th scope="col" className="trial-compare__fact-label">
                <span className="visually-hidden">Fact</span>
              </th>
              {results.map((result) => (
                <th
                  scope="col"
                  key={result.nct_id}
                  className="trial-compare__trial"
                >
                  <span className="trial-compare__trial-title">
                    {result.title || 'Untitled trial'}
                  </span>{' '}
                  <a
                    className="nct-id trial-compare__id"
                    href={registryUrl(result.nct_id)}
                    target="_blank"
                    rel="noreferrer noopener"
                    aria-label={`${result.nct_id} on ClinicalTrials.gov (opens in a new tab)`}
                  >
                    {result.nct_id}{' '}
                    <span aria-hidden="true">↗</span>
                  </a>{' '}
                  <button
                    type="button"
                    className="trial-compare__brief"
                    onClick={() => onOpenTrial(result.nct_id)}
                  >
                    View trial brief
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {labels.map((label, rowIndex) => (
              <tr key={label}>
                <th scope="row" className="trial-compare__fact-label">
                  {label}
                </th>
                {results.map((result, columnIndex) => (
                  <td key={result.nct_id}>
                    {label === 'Status' ? (
                      <StatusBadge
                        status={result.brief?.status ?? result.status}
                      />
                    ) : (
                      allFacts[columnIndex][rowIndex].value
                    )}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  )
}
