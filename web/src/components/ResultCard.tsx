import { useId, useState } from 'react'
import type { SearchResult } from '../api'
import { formatPhase } from '../lib/format'
import { renderSnippet } from '../lib/snippet'
import { StatusBadge } from './StatusBadge'

interface ResultCardProps {
  result: SearchResult
  /** Opens the trial detail view for this NCT id. */
  onOpenTrial: (nctId: string) => void
}

/** One ranked search hit with its per-term ranking explanation. */
export function ResultCard({ result, onOpenTrial }: ResultCardProps) {
  const [showWhy, setShowWhy] = useState(false)
  const titleId = useId()
  const whyId = useId()

  return (
    <article className="result-card" aria-labelledby={titleId}>
      <h2 id={titleId} className="result-title">
        {result.title}
      </h2>

      <p className="result-meta">
        <span className="nct-id">{result.nct_id}</span>
        <StatusBadge status={result.status} />
        <span className="phase">Phase: {formatPhase(result.phase)}</span>
        <span className="score" title="BM25F-lite relevance score">
          Score {result.score.toFixed(2)}
        </span>
      </p>

      {result.conditions.length > 0 && (
        <ul className="conditions" aria-label="Conditions">
          {result.conditions.map((condition) => (
            <li key={condition}>{condition}</li>
          ))}
        </ul>
      )}

      <p className="snippet">{renderSnippet(result.snippet, result.nct_id)}</p>

      <div className="result-actions">
        <button type="button" onClick={() => onOpenTrial(result.nct_id)}>
          View trial details
        </button>
        <button
          type="button"
          aria-expanded={showWhy}
          aria-controls={showWhy ? whyId : undefined}
          onClick={() => setShowWhy((open) => !open)}
        >
          {showWhy ? 'Hide why this result' : 'Why this result'}
        </button>
      </div>

      {showWhy && (
        <section id={whyId} className="why-panel" aria-label="Ranking explanation">
          <h3>Why this result</h3>
          {result.explanation.terms.length === 0 ? (
            <p>No term contributions were returned for this result.</p>
          ) : (
            <table>
              <caption>Per-term BM25 contributions</caption>
              <thead>
                <tr>
                  <th scope="col">Term</th>
                  <th scope="col">IDF</th>
                  <th scope="col">Contribution</th>
                </tr>
              </thead>
              <tbody>
                {result.explanation.terms.map((term, index) => (
                  <tr key={`${term.term}-${index}`}>
                    <th scope="row">{term.term}</th>
                    <td>{term.idf.toFixed(3)}</td>
                    <td>{term.contribution.toFixed(3)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="hint">
            {result.explanation.reranker
              ? 'The reranker score below is the final ranking score; the term contributions are the BM25F retrieval inputs.'
              : `Score ${result.score.toFixed(3)} combines these term contributions with field weights.`}
          </p>
          {result.explanation.reranker && (
            <section
              className="reranker-panel"
              aria-label="Reranker explanation"
            >
              <h4>Reranker</h4>
              <p>
                Reranker score{' '}
                {result.explanation.reranker.score.toFixed(3)} is the final
                ranking score for this result.
              </p>
              {result.explanation.reranker.top_features.length > 0 && (
                <table>
                  <caption>Top reranker feature contributions</caption>
                  <thead>
                    <tr>
                      <th scope="col">Feature</th>
                      <th scope="col">Value</th>
                      <th scope="col">Contribution</th>
                    </tr>
                  </thead>
                  <tbody>
                    {result.explanation.reranker.top_features.map(
                      (feature) => (
                        <tr key={feature.name}>
                          <th scope="row">{feature.name}</th>
                          <td>{feature.value.toFixed(3)}</td>
                          <td>{feature.contribution.toFixed(3)}</td>
                        </tr>
                      ),
                    )}
                  </tbody>
                </table>
              )}
            </section>
          )}
        </section>
      )}
    </article>
  )
}
