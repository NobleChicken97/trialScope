import { useId, useState } from 'react'
import type { Explanation } from '../api'
import {
  expansions,
  fieldLabel,
  topFieldContributions,
} from '../lib/explanation'
import type { TopContribution } from '../lib/explanation'

interface RankingExplanationProps {
  /** Per-term explanation from the search response. */
  explanation: Explanation
  /** Final score of the result; used only for contribution shares. */
  score: number
  /** Registry id used to name the table caption and its scroll region. */
  nctId?: string
}

/** Lowercase a field label for inline prose (`Official title` -> `official title`). */
function inlineFieldLabel(field: string | undefined): string {
  const label = fieldLabel(field)
  return label.charAt(0).toLowerCase() + label.slice(1)
}

/** Consecutive entries for the same term, so the summary names the term once. */
function groupByTerm(
  entries: readonly TopContribution[],
): { term: string; entries: TopContribution[] }[] {
  const groups: { term: string; entries: TopContribution[] }[] = []
  for (const entry of entries) {
    const last = groups[groups.length - 1]
    if (last !== undefined && last.term === entry.term) {
      last.entries.push(entry)
    } else {
      groups.push({ term: entry.term, entries: [entry] })
    }
  }
  return groups
}

/** Locale-free fixed-point formatting, with an em dash for bad input. */
function fixed(value: number, digits: number): string {
  return Number.isFinite(value) ? value.toFixed(digits) : '—'
}

/**
 * The per-result ranking explanation: a one-line "Why this ranked" summary
 * and a disclosure holding the full per-field BM25F table.
 *
 * The summary names the strongest distinct terms and their shares, marks
 * concept-expansion terms separately, and never invents a reason: every label
 * and figure comes from `explanation`. The table is wrapped in a labelled,
 * focusable horizontal scroll region so the six columns stay legible at
 * 320 px without widening the page. Nothing renders when the API returned no
 * term contributions.
 */
export function RankingExplanation({
  explanation,
  score,
  nctId,
}: RankingExplanationProps) {
  const [open, setOpen] = useState(false)
  const panelId = useId()
  const terms = explanation.terms
  if (terms.length === 0) return null

  const top = topFieldContributions(terms, score, 3)
  const expanded = expansions(terms)
  const reranker = explanation.reranker
  const target = nctId && nctId.trim() !== '' ? nctId : null
  const caption = target
    ? `Ranking contributions for ${target}`
    : 'Ranking contributions'
  const rerankerCaption = target
    ? `Reranker features for ${target}`
    : 'Reranker features'

  return (
    <section
      className="ranking-explanation"
      aria-label={
        target ? `Ranking explanation for ${target}` : 'Ranking explanation'
      }
    >
      <div className="ranking-explanation__summary">
        <h3 className="mono-label ranking-explanation__label">
          Ranking
        </h3>
        {top.length > 0 && (
          <span className="ranking-explanation__items">
            {groupByTerm(top).map((group, index) => (
              <span
                className="ranking-explanation__item"
                key={`${group.term}-${index}`}
              >
                {index > 0 && <span aria-hidden="true"> · </span>}
                {group.term}
                {' — '}
                {group.entries.map((entry, position) => (
                  <span key={`${entry.field ?? 'field'}-${position}`}>
                    {position > 0 && ', '}
                    {entry.field && (
                      <span className="ranking-explanation__field">
                        {inlineFieldLabel(entry.field)}{' '}
                      </span>
                    )}
                    <span className="ranking-explanation__share ranking-explanation__num">
                      {Math.round(entry.share * 100)}%
                    </span>
                  </span>
                ))}
              </span>
            ))}
          </span>
        )}
        {expanded.length > 0 && (
          <span className="ranking-explanation__expansion">
            + {expanded.length === 1 ? 'expansion' : 'expansions'}:{' '}
            {expanded.join(', ')}
          </span>
        )}
        <button
          type="button"
          className="ranking-explanation__toggle"
          aria-expanded={open}
          aria-controls={panelId}
          onClick={() => setOpen((value) => !value)}
        >
          <span aria-hidden="true">{open ? '−' : '+'}</span>
          {open ? 'Hide ranking detail' : 'Ranking detail'}
        </button>
      </div>

      {/* The panel stays in the DOM while collapsed so aria-controls always
          names an existing element; `hidden` removes it from layout and the
          accessibility tree until the disclosure opens. */}
      <div id={panelId} className="ranking-explanation__panel" hidden={!open}>
          <div
            className="ranking-explanation__table-wrap"
            role="region"
            aria-label={caption}
            tabIndex={0}
          >
            <table className="ranking-explanation__table">
              <caption>{caption}</caption>
              <thead>
                <tr>
                  <th scope="col">Term</th>
                  <th scope="col">Field</th>
                  <th scope="col" className="ranking-explanation__num">
                    TF
                  </th>
                  <th scope="col" className="ranking-explanation__num">
                    IDF
                  </th>
                  <th scope="col" className="ranking-explanation__num">
                    Weight
                  </th>
                  <th scope="col" className="ranking-explanation__num">
                    Contribution
                  </th>
                </tr>
              </thead>
              <tbody>
                {terms.map((term, index) => (
                  <tr key={`${term.term}-${term.field ?? ''}-${index}`}>
                    <th scope="row">{term.term}</th>
                    <td>{term.field ? fieldLabel(term.field) : '—'}</td>
                    <td className="ranking-explanation__num">
                      {term.tf === undefined ? '—' : String(term.tf)}
                    </td>
                    <td className="ranking-explanation__num">
                      {fixed(term.idf, 3)}
                    </td>
                    <td className="ranking-explanation__num">
                      {term.weight === undefined
                        ? '—'
                        : fixed(term.weight, 1)}
                    </td>
                    <td className="ranking-explanation__num">
                      {fixed(term.contribution, 2)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {reranker && (
            <section
              className="ranking-explanation__reranker"
              aria-label="Reranker explanation"
            >
              <h4 className="mono-label ranking-explanation__reranker-title">
                Reranker
              </h4>
              <p className="ranking-explanation__reranker-score">
                Model score{' '}
                <span className="ranking-explanation__num">
                  {fixed(reranker.score, 2)}
                </span>
              </p>
              {reranker.top_features.length > 0 && (
                <div
                  className="ranking-explanation__table-wrap"
                  role="region"
                  aria-label={rerankerCaption}
                  tabIndex={0}
                >
                  <table className="ranking-explanation__table">
                    <caption>{rerankerCaption}</caption>
                    <thead>
                      <tr>
                        <th scope="col">Feature</th>
                        <th scope="col" className="ranking-explanation__num">
                          Value
                        </th>
                        <th scope="col" className="ranking-explanation__num">
                          Contribution
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      {reranker.top_features.map((feature) => (
                        <tr key={feature.name}>
                          <th scope="row">{feature.name}</th>
                          <td className="ranking-explanation__num">
                            {fixed(feature.value, 2)}
                          </td>
                          <td className="ranking-explanation__num">
                            {fixed(feature.contribution, 2)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </section>
          )}

          {open && (
            <p className="ranking-explanation__note">
              {reranker
                ? "Each row is one term's BM25F score in one field; these contributions add up to the retrieval score, which the reranker rescores. A concept-expansion term is weighted half."
                : "Each row is one term's BM25F score in one field; the contributions add up to the result's score. A concept-expansion term is weighted half."}
            </p>
          )}
      </div>
    </section>
  )
}
