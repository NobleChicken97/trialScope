import { useId, useState } from 'react'
import type { CSSProperties } from 'react'
import type { SearchResult } from '../api'
import { formatPhase } from '../lib/format'
import { renderSnippet } from '../lib/snippet'
import { StatusBadge } from './StatusBadge'
interface ResultCardProps {
  result: SearchResult
  /** 1-based relevance rank, shown in the left mono gutter. */
  rank?: number
  /** Opens the trial detail view for this NCT id. */
  onOpenTrial: (nctId: string) => void
}
/**
 * One ranked search hit, set as an editorial entry rather than a card.
 *
 * The left gutter carries the relevance rank and the registry id, the body
 * carries the title, a mono metadata row, the highlighted snippet and the
 * ranking disclosure. Entries are separated by hairline rules, so the card
 * itself is transparent with square corners and no shadow.
 */
export function ResultCard({ result, rank, onOpenTrial }: ResultCardProps) {
  const [showWhy, setShowWhy] = useState(false)
  const titleId = useId()
  const whyId = useId()
  const rankLabel =
    rank === undefined ? null : String(rank).padStart(2, '0')
  // Stagger position for the results entrance, capped at eight steps so a
  // long list does not keep a reader waiting.
  const enterIndex = Math.min(Math.max(rank ?? 1, 1) - 1, 7)
  const style = { '--enter-index': enterIndex } as CSSProperties
  return (
    <article className="result-card" aria-labelledby={titleId} style={style}>
      <div className="result-card__gutter">
        {rankLabel !== null && (
          <span className="result-card__rank">
            <span aria-hidden="true">{rankLabel}</span>
            <span className="visually-hidden">Rank {rank}</span>
          </span>
        )}
        <span className="nct-id result-card__id">{result.nct_id}</span>
      </div>
      <div className="result-card__body">
        <h2 id={titleId} className="result-title">
          {result.title}
        </h2>
        <p className="result-meta">
          <StatusBadge status={result.status} />
          <span className="result-meta__item result-meta__phase">
            {formatPhase(result.phase)}
          </span>
          {result.conditions.map((condition) => (
            <span
              className="result-meta__item result-meta__condition"
              key={condition}
            >
              {condition}
            </span>
          ))}
          <span className="score result-meta__item" title="Final ranking score">
            Score {result.score.toFixed(2)}
          </span>
        </p>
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
          <section
            id={whyId}
            className="why-panel"
            aria-label="Ranking explanation"
          >
            <h3 className="mono-label why-panel__title">Why this result</h3>
            {result.explanation.terms.length === 0 ? (
              <p>No term contributions were returned for this result.</p>
            ) : (
              <table className="why-table">
                <caption>Per-term BM25 contributions</caption>
                <thead>
                  <tr>
                    <th scope="col">Term</th>
                    <th scope="col">Field</th>
                    <th scope="col">Contribution</th>
                  </tr>
                </thead>
                <tbody>
                  {result.explanation.terms.map((term, index) => (
                    <tr key={`${term.term}-${term.field ?? ''}-${index}`}>
                      <th scope="row">{term.term}</th>
                      <td>{term.field ?? '—'}</td>
                      <td>{term.contribution.toFixed(3)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            <p className="hint">
              {result.explanation.reranker
                ? 'The reranker score below is the final ranking score; the term contributions are the BM25F retrieval inputs, one row per scored field.'
                : `Score ${result.score.toFixed(3)} combines these term contributions with field weights.`}
            </p>
            {result.explanation.reranker && (
              <section
                className="reranker-panel"
                aria-label="Reranker explanation"
              >
                <h4 className="mono-label">Reranker</h4>
                <p>
                  Reranker score{' '}
                  {result.explanation.reranker.score.toFixed(3)} is the final
                  ranking score for this result.
                </p>
                {result.explanation.reranker.top_features.length > 0 && (
                  <table className="why-table">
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
      </div>
    </article>
  )
}
