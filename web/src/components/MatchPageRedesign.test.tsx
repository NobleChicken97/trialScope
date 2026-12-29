import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import {
  MATCH_WORDING,
  SAFETY,
  jsonResponse,
  mockApi,
} from '../test/helpers'
import { MatchPage } from './MatchPage'

/** Fills the minimum profile needed for a valid submit. */
async function fillMinimalProfile(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText('Age (years)'), '45')
  await user.selectOptions(screen.getByLabelText('Sex'), 'female')
  await user.type(screen.getByLabelText('Conditions'), 'breast cancer')
}

/** Fills a profile, submits it and waits for the first verdict panel. */
async function runMatch(user: ReturnType<typeof userEvent.setup>) {
  await fillMinimalProfile(user)
  await user.click(screen.getByRole('button', { name: 'Match trials' }))
  return screen.findByRole('heading', { name: /likely eligible \(1\)/i })
}

/** The verdict panel that owns a heading. */
function panelOf(heading: HTMLElement): HTMLElement {
  const panel = heading.closest('section')
  if (!(panel instanceof HTMLElement)) throw new Error('panel not found')
  return panel
}

afterEach(() => {
  vi.unstubAllGlobals()
  delete document.documentElement.dataset.theme
})

describe('MatchPage spec sheet', () => {
  it('keeps every profile control in the ruled layout, including chips and labs', () => {
    const { container } = render(<MatchPage />)

    expect(container.querySelector('.match-layout')).toBeInTheDocument()
    expect(container.querySelector('.eligibility-figure')).toBeInTheDocument()
    expect(
      container.querySelectorAll('svg.eligibility-diagram'),
    ).toHaveLength(2)
    expect(container.querySelectorAll('.match-row')).toHaveLength(4)
    for (const label of [
      'Age (years)',
      'Sex',
      'Performance status (ECOG)',
      'Pregnant',
      'Conditions',
      'Medications',
      'Free-text notes',
    ]) {
      expect(screen.getByLabelText(label)).toBeInTheDocument()
    }
    expect(screen.getByRole('button', { name: 'Add lab value' })).toBeInTheDocument()
  })

  it('shows comma-separated entries as removable chips without changing the input', async () => {
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(
      screen.getByLabelText('Conditions'),
      'breast cancer, diabetes',
    )
    expect(screen.getByLabelText('Conditions')).toHaveValue(
      'breast cancer, diabetes',
    )
    expect(screen.getByText('breast cancer')).toBeInTheDocument()
    expect(screen.getByText('diabetes')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Remove condition breast cancer' }),
    )

    expect(screen.getByLabelText('Conditions')).toHaveValue('diabetes')
    expect(screen.queryByText('breast cancer')).not.toBeInTheDocument()
  })
})

describe('MatchPage verdict panels', () => {
  it('renders a display count, a mono kicker and a status flag per panel', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)
    await runMatch(user)

    const likely = panelOf(
      screen.getByRole('heading', { name: /likely eligible \(1\)/i }),
    )
    expect(
      within(likely).getByText('Verdict 01 / few unknowns'),
    ).toBeInTheDocument()
    expect(
      within(likely).getByText('01', { selector: '.verdict-panel__count' }),
    ).toBeInTheDocument()
    expect(
      within(likely).getByText('No criterion counts against this group'),
    ).toBeInTheDocument()

    const possibly = panelOf(
      screen.getByRole('heading', { name: /possibly eligible \(1\)/i }),
    )
    expect(
      within(possibly).getByText('Verdict 02 / unknowns remain'),
    ).toBeInTheDocument()
    expect(
      within(possibly).getByText('01', { selector: '.verdict-panel__count' }),
    ).toBeInTheDocument()

    const ineligible = panelOf(
      screen.getByRole('heading', { name: /likely ineligible \(1\)/i }),
    )
    expect(
      within(ineligible).getByText('Verdict 03 / criteria count against'),
    ).toBeInTheDocument()
    expect(
      within(ineligible).getByText(
        'At least one criterion counts against this group',
      ),
    ).toBeInTheDocument()
  })

  it('expands a result into criterion rows with kind, result, confidence and text', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)
    await runMatch(user)

    const card = await screen.findByRole('article', {
      name: /example therapy for breast cancer/i,
    })
    await user.click(within(card).getByRole('button', { name: 'Show criteria' }))

    expect(within(card).getByText('Age')).toBeInTheDocument()
    const evaluated = within(card).getByRole('list', {
      name: 'Evaluated criteria',
    })
    expect(within(evaluated).getByText('Satisfied')).toBeInTheDocument()
    expect(within(card).getByText('confidence 0.90')).toHaveClass(
      'confidence-chip',
    )
    expect(within(card).getByText('field age')).toBeInTheDocument()
    expect(
      within(card).getByText('Age between 18 and 75 years'),
    ).toBeInTheDocument()
    expect(within(card).getByText(/age 45 is within 18-75/)).toBeInTheDocument()

    const unknown = within(card).getByRole('region', {
      name: /unknown criteria/i,
    })
    expect(
      within(unknown).getByRole('heading', { name: 'Unknown criteria (1)' }),
    ).toBeInTheDocument()
    expect(within(unknown).getByText('Condition')).toBeInTheDocument()
    expect(
      within(unknown).getByText('Diagnosis of breast cancer'),
    ).toBeInTheDocument()
  })
})

describe('MatchPage legend and safety wording', () => {
  it('shows how to read satisfied, violated and unknown before a match', () => {
    render(<MatchPage />)

    expect(
      screen.getByRole('heading', { name: 'How to read this' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Satisfied')).toBeInTheDocument()
    expect(screen.getByText('Violated')).toBeInTheDocument()
    expect(screen.getByText('Unknown')).toBeInTheDocument()
    expect(
      screen.getByText(/Missing information must not hide a trial/),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Unknown criteria are counted in their own group/),
    ).toBeInTheDocument()
    expect(screen.getByText('No results yet.')).toBeInTheDocument()
  })

  it('asserts the allowed wording verbatim and never an eligibility claim', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)
    await runMatch(user)

    // Three screen groups plus the print-only summary (wording in its
    // header, safety in its footer).
    expect(screen.getAllByText(MATCH_WORDING)).toHaveLength(4)
    expect(screen.getAllByText(SAFETY)).toHaveLength(4)
    expect(screen.getByText(/Not medical advice/)).toBeInTheDocument()
    expect(document.body.textContent?.toLowerCase()).not.toContain(
      'you are eligible',
    )
  })
})

describe('MatchPage states', () => {
  it('shows a loading state while the match request is in flight', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn((input: RequestInfo | URL) => {
        if (String(input).includes('/api/v1/match')) {
          return new Promise<Response>(() => {})
        }
        return Promise.resolve(
          jsonResponse({ suggestions: [], extracted: [], safety: SAFETY }),
        )
      }),
    )
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByText('Matching the profile against the rule set…'),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Matching…' })).toBeDisabled()
  })
})

describe.each(['dark', 'light'] as const)(
  'match page axe in the %s theme',
  (theme) => {
    it('passes axe with the profile sheet, legend and an expanded verdict row', async () => {
      document.documentElement.dataset.theme = theme
      mockApi()
      const user = userEvent.setup()
      const { container } = render(
        <main>
          <MatchPage />
        </main>,
      )

      await runMatch(user)
      const card = await screen.findByRole('article', {
        name: /example therapy for breast cancer/i,
      })
      await user.click(
        within(card).getByRole('button', { name: 'Show criteria' }),
      )

      expect(document.documentElement.dataset.theme).toBe(theme)
      await expectNoA11yViolations(container)
    })
  },
)
