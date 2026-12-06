import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { SearchResult } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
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

    await user.click(screen.getByRole('button', { name: 'Why this result' }))
    await expectNoA11yViolations(container)
  })

  it('toggles the per-term ranking explanation', async () => {
    const user = userEvent.setup()
    render(<ResultCard result={result} onOpenTrial={vi.fn()} />)

    const toggle = screen.getByRole('button', { name: 'Why this result' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('table', { name: /per-term/i }),
    ).toBeInTheDocument()
    expect(screen.getByRole('rowheader', { name: 'breast' })).toBeInTheDocument()
    expect(screen.getByRole('rowheader', { name: 'cancer' })).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Hide why this result' }))
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })

  it('opens the trial detail view', async () => {
    const onOpenTrial = vi.fn()
    const user = userEvent.setup()
    render(<ResultCard result={result} onOpenTrial={onOpenTrial} />)

    await user.click(screen.getByRole('button', { name: 'View trial details' }))
    expect(onOpenTrial).toHaveBeenCalledWith('NCT01234567')
  })
})
