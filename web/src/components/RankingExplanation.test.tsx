import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
import type { Explanation } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { RankingExplanation } from './RankingExplanation'

const explanation: Explanation = {
  terms: [
    {
      term: 'diabetes',
      field: 'brief_title',
      idf: 1.8288804,
      tf: 1,
      contribution: 4.584245,
      weight: 1,
    },
    {
      term: 'diabetes',
      field: 'official_title',
      idf: 1.8288804,
      tf: 1,
      contribution: 5.0525146,
      weight: 1,
    },
    {
      term: 'diabetes',
      field: 'summary',
      idf: 1.8288804,
      tf: 2,
      contribution: 3.2477283,
      weight: 1,
    },
  ],
}

describe('RankingExplanation', () => {
  it('renders a summary line and keeps the table collapsed by default', () => {
    render(
      <RankingExplanation
        explanation={explanation}
        score={28.825583}
        nctId="NCT02362607"
      />,
    )

    expect(
      screen.getByRole('heading', { name: 'Ranking' }),
    ).toBeInTheDocument()
    // Field-level entries: the same term appears once per field, so the
    // summary names where it matched instead of collapsing to a single 100%.
    expect(screen.getAllByText(/diabetes/).length).toBeGreaterThan(0)
    expect(screen.getByText('official title')).toBeInTheDocument()
    expect(screen.getByText('18%')).toBeInTheDocument()

    const toggle = screen.getByRole('button', { name: 'Ranking detail' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    // The panel stays in the DOM (hidden) while collapsed so aria-controls
    // always names an existing element.
    const panelId = toggle.getAttribute('aria-controls') ?? ''
    expect(document.getElementById(panelId)).toBeInTheDocument()
    expect(document.getElementById(panelId)).toHaveAttribute('hidden')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })

  it('opens the table and shows every payload row with reader-facing labels', async () => {
    const user = userEvent.setup()
    render(
      <RankingExplanation
        explanation={explanation}
        score={28.825583}
        nctId="NCT02362607"
      />,
    )

    const toggle = screen.getByRole('button', { name: 'Ranking detail' })
    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(toggle).toHaveAccessibleName('Hide ranking detail')
    expect(toggle.getAttribute('aria-controls')).toBe(
      document.getElementById(toggle.getAttribute('aria-controls') ?? '')?.id,
    )

    const region = screen.getByRole('region', {
      name: 'Ranking contributions for NCT02362607',
    })
    expect(region).toHaveAttribute('tabindex', '0')

    const table = within(region).getByRole('table', {
      name: 'Ranking contributions for NCT02362607',
    })
    const headers = within(table)
      .getAllByRole('columnheader')
      .map((header) => header.textContent)
    expect(headers).toEqual([
      'Term',
      'Field',
      'TF',
      'IDF',
      'Weight',
      'Contribution',
    ])

    const rows = within(table).getAllByRole('row')
    // One header row plus one row per API term/field entry.
    expect(rows).toHaveLength(4)
    const first = within(rows[1])
    expect(first.getByRole('rowheader', { name: 'diabetes' })).toBeInTheDocument()
    expect(first.getByText('Title')).toBeInTheDocument()
    expect(first.getByText('1.829')).toBeInTheDocument()
    expect(first.getByText('4.58')).toBeInTheDocument()
    expect(first.getByText('1.0')).toBeInTheDocument()
    expect(first.getByText('1')).toBeInTheDocument()

    const second = within(rows[2])
    expect(second.getByText('Official title')).toBeInTheDocument()
    expect(second.getByText('5.05')).toBeInTheDocument()

    const third = within(rows[3])
    expect(third.getByText('Summary')).toBeInTheDocument()
    expect(third.getByText('3.25')).toBeInTheDocument()

    expect(
      screen.getByText(/the contributions add up to the result's score/),
    ).toBeInTheDocument()
    expect(screen.getByText(/weighted half/)).toBeInTheDocument()
  })

  it('identifies concept expansions separately only when an expansion ran', () => {
    const { rerender } = render(
      <RankingExplanation
        explanation={explanation}
        score={28.825583}
        nctId="NCT02362607"
      />,
    )
    expect(screen.queryByText(/expansion/i)).not.toBeInTheDocument()

    rerender(
      <RankingExplanation
        explanation={{
          terms: [
            { ...explanation.terms[0] },
            {
              term: 'sugar',
              field: 'summary',
              idf: 1.5,
              tf: 1,
              contribution: 0.5,
              weight: 0.5,
            },
            {
              term: 'sugar',
              field: 'description',
              idf: 1.5,
              tf: 1,
              contribution: 0.25,
              weight: 0.5,
            },
            {
              term: 'glucose',
              field: 'summary',
              idf: 1.4,
              tf: 1,
              contribution: 0.25,
              weight: 0.5,
            },
          ],
        }}
        score={10}
        nctId="NCT02362607"
      />,
    )

    const note = screen.getByText('+ expansions: sugar, glucose')
    expect(note).toBeInTheDocument()
    expect(note).toHaveTextContent('+ expansions: sugar, glucose')
    // The expansion terms are shown in their own tag, not mixed into the
    // query-term summary entry.
    expect(note.className).toContain('ranking-explanation__expansion')
  })

  it('shows the reranker block only when the payload carries one', async () => {
    const user = userEvent.setup()
    const { rerender } = render(
      <RankingExplanation
        explanation={explanation}
        score={28.825583}
        nctId="NCT02362607"
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Ranking detail' }))
    expect(
      screen.queryByRole('region', { name: 'Reranker explanation' }),
    ).not.toBeInTheDocument()

    rerender(
      <RankingExplanation
        explanation={{
          terms: explanation.terms,
          reranker: {
            score: 2.25,
            top_features: [
              { name: 'bm25_score', value: 3.5, contribution: 1.4 },
              { name: 'phase_match', value: 1, contribution: -0.3 },
            ],
          },
        }}
        score={2.25}
        nctId="NCT02362607"
      />,
    )

    const reranker = screen.getByRole('region', {
      name: 'Reranker explanation',
    })
    expect(within(reranker).getByRole('heading', { name: 'Reranker' })).toBeInTheDocument()
    expect(reranker).toHaveTextContent('Model score 2.25')

    const table = within(reranker).getByRole('table', {
      name: 'Reranker features for NCT02362607',
    })
    expect(within(table).getByRole('rowheader', { name: 'bm25_score' })).toBeInTheDocument()
    expect(within(table).getByText('1.40')).toBeInTheDocument()
    expect(within(table).getByText('-0.30')).toBeInTheDocument()
    expect(
      screen.getByText(/add up to the retrieval score/),
    ).toBeInTheDocument()
  })

  it('renders nothing at all when the API returned no term contributions', () => {
    const { container } = render(
      <RankingExplanation
        explanation={{ terms: [] }}
        score={0}
        nctId="NCT02362607"
      />,
    )
    expect(container).toBeEmptyDOMElement()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('passes axe collapsed and expanded', async () => {
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <RankingExplanation
          explanation={{
            ...explanation,
            reranker: {
              score: 2.25,
              top_features: [
                { name: 'bm25_score', value: 3.5, contribution: 1.4 },
              ],
            },
          }}
          score={2.25}
          nctId="NCT02362607"
        />
      </main>,
    )
    await expectNoA11yViolations(container)
    await user.click(screen.getByRole('button', { name: 'Ranking detail' }))
    await expectNoA11yViolations(container)
  })
})
