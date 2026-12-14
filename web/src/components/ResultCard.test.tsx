import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { SearchResult } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { searchResponse } from '../test/helpers'
import { ResultCard } from './ResultCard'

const result: SearchResult = {
  nct_id: 'NCT01234567',
  title: 'A study of example therapy for breast cancer',
  status: 'RECRUITING',
  phase: 'PHASE2',
  conditions: ['Breast cancer'],
  snippet: 'The trial studies <mark>breast cancer</mark> treatment.',
  score: 3.5,
  explanation: {
    terms: [
      { term: 'breast', idf: 2.1, contribution: 1.2 },
      { term: 'cancer', idf: 1.7, contribution: 0.9 },
    ],
  },
}

const reranked: SearchResult = {
  ...result,
  score: 2.25,
  explanation: {
    terms: result.explanation.terms,
    reranker: {
      score: 2.25,
      top_features: [
        { name: 'bm25_score', value: 3.5, contribution: 1.4 },
        { name: 'phase_match', value: 1, contribution: -0.3 },
      ],
    },
  },
}

describe('ResultCard', () => {
  it('renders the title, NCT id, status text and highlighted snippet', () => {
    const { container } = render(
      <ResultCard result={result} onOpenTrial={vi.fn()} />,
    )

    expect(
      screen.getByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
    expect(screen.getByText('NCT01234567')).toBeInTheDocument()
    expect(screen.getByText(/Phase 2/)).toBeInTheDocument()
    expect(container.querySelector('.status-badge')).toHaveTextContent(
      'Recruiting',
    )
    expect(screen.getByText('breast cancer').tagName).toBe('MARK')
  })

  it('escapes HTML in server snippets so only <mark> survives', () => {
    const attack =
      '<img src=x onerror="alert(1)"><mark>allowed</mark><script>alert(2)</script>'
    const { container } = render(
      <ResultCard result={{ ...result, snippet: attack }} onOpenTrial={vi.fn()} />,
    )

    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('script')).toBeNull()
    expect(container.querySelector('mark')).toHaveTextContent('allowed')
    expect(container.querySelector('.snippet')?.textContent).toContain(
      '<img src=x onerror="alert(1)">',
    )
  })

  it('passes axe, including the expanded ranking explanation', async () => {
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <ResultCard result={result} onOpenTrial={vi.fn()} />
      </main>,
    )
    await expectNoA11yViolations(container)

    await user.click(screen.getByRole('button', { name: 'Ranking detail' }))
    await expectNoA11yViolations(container)
  })

  it('toggles the per-term ranking explanation', async () => {
    const user = userEvent.setup()
    render(<ResultCard result={result} onOpenTrial={vi.fn()} />)

    const toggle = screen.getByRole('button', { name: 'Ranking detail' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('table', {
        name: 'Ranking contributions for NCT01234567',
      }),
    ).toBeInTheDocument()
    expect(screen.getByRole('rowheader', { name: 'breast' })).toBeInTheDocument()
    expect(screen.getByRole('rowheader', { name: 'cancer' })).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Hide ranking detail' }))
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })

  it('shows the reranker score and top features in the why panel', async () => {
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <ResultCard result={reranked} onOpenTrial={vi.fn()} />
      </main>,
    )

    await user.click(screen.getByRole('button', { name: 'Ranking detail' }))

    const panel = screen.getByRole('region', { name: 'Reranker explanation' })
    expect(panel).toHaveTextContent('Model score 2.25')
    expect(
      screen.getByRole('table', { name: 'Reranker features for NCT01234567' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('rowheader', { name: 'bm25_score' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('rowheader', { name: 'phase_match' }),
    ).toBeInTheDocument()
    await expectNoA11yViolations(container)
  })

  it('opens the trial brief from the primary action', async () => {
    const onOpenTrial = vi.fn()
    const user = userEvent.setup()
    render(<ResultCard result={result} onOpenTrial={onOpenTrial} />)

    await user.click(screen.getByRole('button', { name: 'View trial brief' }))
    expect(onOpenTrial).toHaveBeenCalledWith('NCT01234567')
  })
})

describe('ResultCard brief layout', () => {
  const briefed = searchResponse.results[0]

  it('renders the flags, sentence, four facts and eligibility preview', () => {
    render(<ResultCard result={briefed} rank={1} onOpenTrial={vi.fn()} />)

    expect(
      screen.getByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'A recruiting phase 2 interventional trial for Breast cancer. ' +
          '1,234 participants; ran Aug 2019 to Jul 2021; United States.',
      ),
    ).toBeInTheDocument()
    const facts = screen.getByText('Started').closest('dl') as HTMLElement
    const factText = Array.from(facts.querySelectorAll('dt')).map(
      (term) => term.textContent,
    )
    expect(factText).toEqual(['Started', 'Completed', 'Enrollment', 'Location'])
    expect(within(facts).getByText('Aug 2019')).toBeInTheDocument()
    expect(within(facts).getByText('1,234')).toBeInTheDocument()
    expect(within(facts).getByText('United States')).toBeInTheDocument()
    expect(screen.getByText('15 criteria parsed')).toBeInTheDocument()
    expect(screen.getByText('1 low confidence')).toBeInTheDocument()
    expect(screen.getByText('All sexes')).toBeInTheDocument()
    // The score is a ranking detail, not part of the main brief row.
    expect(screen.queryByText(/^Score /)).not.toBeInTheDocument()
  })

  it('highlights the query in the title and keeps registry text escaped', () => {
    const { container } = render(
      <ResultCard
        result={{ ...briefed, title: 'Breast cancer and <b>markup</b>' }}
        onOpenTrial={vi.fn()}
        query="breast cancer"
      />,
    )
    expect(container.querySelector('b')).toBeNull()
    const heading = screen.getByRole('heading', { level: 2 })
    const marks = Array.from(heading.querySelectorAll('mark'))
    expect(marks.map((mark) => mark.textContent)).toEqual([
      'Breast',
      'cancer',
    ])
    expect(heading.textContent).toBe('Breast cancer and <b>markup</b>')
  })

  it('expands condition chips up to the cap', async () => {
    const many: SearchResult = {
      ...briefed,
      brief: {
        ...briefed.brief!,
        conditions: [
          'Breast cancer',
          'Type 2 diabetes',
          'Hypertension',
          'Asthma',
          'Migraine',
        ],
        interventions: [],
      },
    }
    const user = userEvent.setup()
    render(<ResultCard result={many} onOpenTrial={vi.fn()} />)

    const conditions = screen.getByRole('list', { name: 'Conditions' })
    expect(within(conditions).getAllByRole('listitem')).toHaveLength(4)
    const more = within(conditions).getByRole('button', { name: '+2 more' })
    expect(more).toHaveAttribute('aria-expanded', 'false')

    await user.click(more)
    expect(more).toHaveAttribute('aria-expanded', 'true')
    expect(within(conditions).getAllByRole('listitem')).toHaveLength(6)
    expect(
      within(conditions).getByRole('button', { name: 'Show fewer' }),
    ).toBeInTheDocument()
  })

  it('links to the registry entry safely', () => {
    render(<ResultCard result={briefed} onOpenTrial={vi.fn()} />)
    const link = screen.getByRole('link', { name: /ClinicalTrials.gov/ })
    expect(link).toHaveAttribute(
      'href',
      'https://clinicaltrials.gov/study/NCT01234567',
    )
    expect(link).toHaveAttribute('target', '_blank')
    expect(link).toHaveAttribute('rel', 'noreferrer noopener')
  })

  it('passes axe with the brief and its ranking detail open', async () => {
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <h1>Search</h1>
        <ResultCard result={briefed} onOpenTrial={vi.fn()} />
      </main>,
    )
    await expectNoA11yViolations(container)
    await user.click(screen.getByRole('button', { name: 'Ranking detail' }))
    await expectNoA11yViolations(container)
  })

  it('falls back to the earlier layout when the server sends no brief', () => {
    const { container } = render(
      <ResultCard result={{ ...briefed, brief: null }} onOpenTrial={vi.fn()} />,
    )
    expect(container.querySelector('.result-meta')).not.toBeNull()
    expect(container.querySelector('.fact-strip')).toBeNull()
    expect(screen.getByText(/^Score 3.50$/)).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'View trial brief' }),
    ).toBeInTheDocument()
  })
})
