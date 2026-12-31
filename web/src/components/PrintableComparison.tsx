import { useState } from 'react'
import type { SearchResult } from '../api'
import { formatDate, registryUrl } from '../lib/brief'
import { SNAPSHOT_DATE } from '../lib/siteFacts'
import { compareFacts } from './TrialComparison'

/** Authority sentence shared with the trial sheet footer (TrialDetail) and
 *  the eligibility summary footer (PrintableMatchSummary); copied verbatim
 *  so the print footer never drifts from the other printouts. */
const AUTHORITY_SENTENCE =
  'The official registry entry and the trial contact are the authority for any trial.'

/** One compared trial in the printout: title, registry link and every fact. */
function PrintTrial({ result }: { result: SearchResult }) {
  return (
    <section className="print-compare__trial">
      <h3>{result.title || 'Untitled trial'}</h3>
      <p>
        <a href={registryUrl(result.nct_id)}>{result.nct_id}</a>
      </p>
      <dl className="print-compare__facts">
        {compareFacts(result).map((fact) => (
          <div className="print-compare__fact" key={fact.label}>
            <dt>{fact.label}</dt>
            <dd>{fact.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  )
}

/**
 * Print-only trial comparison rendered from the selected search results.
 *
 * The parent renders this only while the screen comparison is open, so the
 * SSR shells (which never have a comparison) never render it. The generated
 * date is captured in mount state, headings carry no ids, and there are no
 * buttons or inputs: the subtree is paper. The safety line is the search
 * response's own safety statement; the authority and informational lines are
 * the same footer lines `PrintableMatchSummary` prints.
 */
export function PrintableComparison({
  results,
  safety,
}: {
  results: SearchResult[]
  safety: string
}) {
  const [generatedOn] = useState(() =>
    formatDate(new Date().toISOString().slice(0, 10), 'day'),
  )

  return (
    <section className="print-compare">
      <h2>TrialScope trial comparison</h2>
      <p>{`Generated ${generatedOn}`}</p>
      <p>{`Data from ClinicalTrials.gov · Registry snapshot ${SNAPSHOT_DATE}`}</p>
      {results.map((result) => (
        <PrintTrial key={result.nct_id} result={result} />
      ))}
      <footer className="print-compare__footer">
        <p>{safety}</p>
        <p>{AUTHORITY_SENTENCE}</p>
        <p>
          Informational only — not medical advice. Confirm with the study
          team or the official registry entry before enrolling.
        </p>
      </footer>
    </section>
  )
}
