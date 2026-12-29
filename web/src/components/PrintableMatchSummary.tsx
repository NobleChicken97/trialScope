import { useState } from 'react'
import type { MatchEntry, MatchResponse } from '../api'
import { formatDate, registryUrl } from '../lib/brief'
import { formatKind, isUnknown, parseCriterionLine } from '../lib/criteria'
import type { CriterionLine } from '../lib/criteria'
import { SNAPSHOT_DATE } from '../lib/siteFacts'

/** Authority sentence shared with the trial sheet footer (TrialDetail). */
const AUTHORITY_SENTENCE =
  'The official registry entry and the trial contact are the authority for any trial.'

/** One criterion, printed in full: kind, result, confidence, profile field,
 *  the complete criterion text (never the screen card's 140-char truncation)
 *  and the server's reason. */
function PrintCriterion({ line }: { line: CriterionLine }) {
  return (
    <li className="print-summary__criterion">
      <p className="print-summary__criterion-head">
        {line.id !== '' && <span>#{line.id}</span>}{' '}
        <span>{formatKind(line.kind)}</span>{' '}
        <span>{line.result}</span>
        {line.confidence !== '' && (
          <>
            {' '}
            <span>{`confidence ${line.confidence}`}</span>
          </>
        )}
        {line.profileField !== 'none' && (
          <>
            {' '}
            <span>{`field ${line.profileField}`}</span>
          </>
        )}
      </p>
      {line.text !== '' && <p>{line.text}</p>}
      <p>{line.reason}</p>
    </li>
  )
}

/** Sort rank for decided criteria: Satisfied first, then Violated. */
function decidedRank(line: CriterionLine): number {
  if (line.result === 'Satisfied') return 0
  if (line.result === 'Violated') return 1
  return 2
}

/** One matched trial in the printout, with every criterion it was judged on. */
function PrintEntry({ entry }: { entry: MatchEntry }) {
  const lines = entry.explanation.map(parseCriterionLine)
  const decided = lines
    .filter((line) => !isUnknown(line))
    .sort((a, b) => decidedRank(a) - decidedRank(b))
  const unknown = lines.filter(isUnknown)
  const satisfied = lines.filter((line) => line.result === 'Satisfied').length
  const lastUpdated = entry.brief?.last_update_date

  return (
    <section className="print-summary__entry">
      <h4>{entry.title || 'Untitled trial'}</h4>
      <p>
        <a href={registryUrl(entry.nct_id)}>{entry.nct_id}</a>
      </p>
      <p>{`Satisfied ${satisfied} · Violated ${entry.violated_count} · Unknown ${entry.unknown_count}`}</p>
      {lastUpdated && (
        <p>{`Last updated ${formatDate(lastUpdated, 'day')}`}</p>
      )}

      {decided.length === 0 ? (
        <p>No criterion could be decided.</p>
      ) : (
        <ul>
          {decided.map((line, index) => (
            <PrintCriterion key={`${line.id}-${index}`} line={line} />
          ))}
        </ul>
      )}

      {unknown.length > 0 && (
        <section className="print-summary__unknown">
          <h4>{`Unknown criteria (${unknown.length})`}</h4>
          <ul>
            {unknown.map((line, index) => (
              <PrintCriterion key={`${line.id}-${index}`} line={line} />
            ))}
          </ul>
        </section>
      )}
    </section>
  )
}

/**
 * Print-only eligibility summary rendered from the match response state.
 *
 * The parent renders this only once a response exists, so the SSR shells
 * (which never have a response) never render it and never suspend. The
 * generated date is captured in mount state for the same reason: no `Date`
 * call happens on any server-render path. Headings carry no ids, so nothing
 * collides with the screen cards' `useId` anchors.
 */
export function PrintableMatchSummary({
  response,
}: {
  response: MatchResponse
}) {
  const [generatedOn] = useState(() =>
    formatDate(new Date().toISOString().slice(0, 10), 'day'),
  )

  const groups = [
    { title: 'Likely eligible', entries: response.likely_eligible },
    { title: 'Possibly eligible', entries: response.possibly_eligible },
    { title: 'Likely ineligible', entries: response.likely_ineligible },
  ]

  return (
    <section className="print-summary">
      <h2>TrialScope eligibility summary</h2>
      <p>{response.wording}</p>
      <p>{`Generated ${generatedOn}`}</p>
      <p>{`Data from ClinicalTrials.gov · Registry snapshot ${SNAPSHOT_DATE}`}</p>

      {groups.map((group) => (
        <section className="print-summary__group" key={group.title}>
          <h3>{group.title}</h3>
          {group.entries.length === 0 ? (
            <p>No trials in this group.</p>
          ) : (
            group.entries.map((entry) => (
              <PrintEntry key={`${entry.nct_id}-${entry.verdict}`} entry={entry} />
            ))
          )}
        </section>
      ))}

      <footer className="print-summary__footer">
        <p>{response.safety}</p>
        <p>{AUTHORITY_SENTENCE}</p>
        <p>
          Informational only — not medical advice. Confirm with the study
          team or the official registry entry before enrolling.
        </p>
      </footer>
    </section>
  )
}
