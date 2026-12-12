import { useId, useState } from 'react'
import type { CSSProperties } from 'react'
import type { SearchResult } from '../api'
import {
  briefSentence,
  eligibilitySummary,
  factItems,
  formatStudyType,
  highlightText,
  matchedFields,
  registryUrl,
} from '../lib/brief'
import { formatPhase } from '../lib/format'
import { renderSnippet } from '../lib/snippet'
import { ChipList } from './ChipList'
import { StatusBadge } from './StatusBadge'

interface ResultCardProps {
  result: SearchResult
  /** 1-based relevance rank, shown in the left mono gutter. */
  rank?: number
  /** Opens the trial detail view for this NCT id. */
  onOpenTrial: (nctId: string) => void
  /** Raw query, used only to highlight matching words in the title. */
  query?: string
}

/**
 * One ranked search hit, set as an editorial brief rather than a card.
 *
 * The left gutter carries the relevance rank and the registry id. The body
 * opens with the status, phase and study type, then the title, a template
 * sentence, four facts, the condition and intervention chips, the matched
 * snippet, an eligibility preview and the actions. The technical ranking
 * table stays behind `Ranking detail`.
 *
 * A result from an older server without a `brief` falls back to the earlier
 * title/meta/snippet layout, so the list never renders an empty card.
 */
export function ResultCard({
  result,
  rank,
  onOpenTrial,
  query,
}: ResultCardProps) {
  const [showWhy, setShowWhy] = useState(false)
  const titleId = useId()
  const whyId = useId()
  const rankLabel = rank === undefined ? null : String(rank).padStart(2, '0')
  // Stagger position for the results entrance, capped at eight steps so a
  // long list does not keep a reader waiting.
  const enterIndex = Math.min(Math.max(rank ?? 1, 1) - 1, 7)
  const style = { '--enter-index': enterIndex } as CSSProperties

  const brief = result.brief ?? null
  const sentence = briefSentence(result)
  const facts = factItems(result)
  const eligibility = eligibilitySummary(result)
  const matched = matchedFields(result.explanation)
  const phase = brief?.phase ?? result.phase
  const hasPhase = Boolean(phase && phase.trim().toUpperCase() !== 'NA')
  const studyType = brief?.study_type
    ? formatStudyType(brief.study_type)
    : ''
  const hasStudyType = studyType !== '' && studyType !== 'Not reported'
  const conditions =
    brief && brief.conditions.length > 0
      ? brief.conditions
      : result.conditions
  const interventions = (brief?.interventions ?? []).map(
    (intervention) => intervention.name,
  )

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
        {brief ? (
          <>
            <p className="result-card__flags">
              <StatusBadge status={brief.status ?? result.status} />
              {hasPhase && (
                <span className="result-tag">{formatPhase(phase)}</span>
              )}
              {hasStudyType && (
                <span className="result-tag">{studyType}</span>
              )}
            </p>
            <h2 id={titleId} className="result-title">
              {highlightText(result.title, query)}
            </h2>
            {sentence !== '' && (
              <p className="result-brief">{sentence}</p>
            )}
            {facts.length > 0 && (
              <dl className="fact-strip">
                {facts.map((fact) => (
                  <div className="fact-strip__item" key={fact.label}>
                    <dt>{fact.label}</dt>
                    <dd>{fact.value}</dd>
                  </div>
                ))}
              </dl>
            )}
            {(conditions.length > 0 || interventions.length > 0) && (
              <div className="result-chips">
                {conditions.length > 0 && (
                  <ChipList
                    items={conditions}
                    label="Conditions"
                    limit={3}
                    cap={12}
                    expandable
                  />
                )}
                {interventions.length > 0 && (
                  <ChipList
                    items={interventions}
                    label="Interventions"
                    limit={2}
                    cap={12}
                    expandable
                  />
                )}
              </div>
            )}
            <div className="result-match">
              <p className="mono-label result-match__label">Why it matched</p>
              <p className="snippet">
                {renderSnippet(result.snippet, result.nct_id)}
              </p>
              {matched !== '' && (
                <p className="hint result-match__fields">
                  Matched in {matched}.
                </p>
              )}
            </div>
            {eligibility && (
              <p className="eligibility-preview">
                <span>
                  {eligibility.total}{' '}
                  {eligibility.total === 1 ? 'criterion' : 'criteria'} parsed
                </span>
                {eligibility.lowConfidence > 0 && (
                  <span>{eligibility.lowConfidence} low confidence</span>
                )}
                <span>{eligibility.age}</span>
                <span>{eligibility.sex}</span>
              </p>
            )}
          </>
        ) : (
          <>
            <h2 id={titleId} className="result-title">
              {highlightText(result.title, query)}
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
              <span
                className="score result-meta__item"
                title="Final ranking score"
              >
                Score {result.score.toFixed(2)}
              </span>
            </p>
            <p className="snippet">
              {renderSnippet(result.snippet, result.nct_id)}
            </p>
          </>
        )}

        <div className="result-actions">
          <button type="button" onClick={() => onOpenTrial(result.nct_id)}>
            View trial brief
          </button>
          <button
            type="button"
            aria-expanded={showWhy}
            aria-controls={showWhy ? whyId : undefined}
            onClick={() => setShowWhy((open) => !open)}
          >
            {showWhy ? 'Hide ranking detail' : 'Ranking detail'}
          </button>
          <a
            className="result-external"
            href={registryUrl(result.nct_id)}
            target="_blank"
            rel="noreferrer noopener"
          >
            ClinicalTrials.gov{' '}
            <span aria-hidden="true">↗</span>
            <span className="visually-hidden"> (opens in a new tab)</span>
          </a>
        </div>

        {showWhy && (
          <section
            id={whyId}
            className="why-panel"
            aria-label="Ranking explanation"
          >
            <h3 className="mono-label why-panel__title">Ranking detail</h3>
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
