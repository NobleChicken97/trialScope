import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { MatchPage } from './MatchPage'
import { expectNoA11yViolations } from '../test/a11y'
import { MATCH_WORDING, jsonResponse, matchResponse, mockApi } from '../test/helpers'

/** Fills the minimum profile needed for a valid submit. */
async function fillMinimalProfile(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText('Age (years)'), '45')
  await user.selectOptions(screen.getByLabelText('Sex'), 'female')
  await user.type(screen.getByLabelText('Conditions'), 'breast cancer')
}

describe('MatchPage', () => {
  it('shows the content warning before any profile field', () => {
    render(<MatchPage />)

    const warning = screen.getByRole('note', {
      name: 'Before you enter a profile',
    })
    expect(warning).toHaveTextContent(
      'Not medical advice. Do not enter names or identifying information. Profiles are processed in memory and never stored.',
    )
  })

  it('passes axe on the initial form', async () => {
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await expectNoA11yViolations(container)
  })

  it('passes axe on the API error state', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse({ error: 'The profile is too large' }, 413)),
    )
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The profile is too large',
    )
    await expectNoA11yViolations(container)
  })

  it('passes axe on the empty-results state', async () => {
    mockApi({
      match: {
        ...matchResponse,
        likely_eligible: [],
        possibly_eligible: [],
        likely_ineligible: [],
      },
    })
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(await screen.findByText(/Showing 0 matched trials/)).toBeInTheDocument()
    expect(screen.getAllByText('No trials in this group.')).toHaveLength(3)
    await expectNoA11yViolations(container)
  })

  it('submits the profile to POST /api/v1/match with the right body', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '45')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    await user.type(
      screen.getByLabelText('Conditions'),
      'breast cancer, diabetes',
    )
    await user.type(screen.getByLabelText('Medications'), 'metformin')

    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    await user.type(screen.getByLabelText('Lab name 1'), 'creatinine')
    await user.type(screen.getByLabelText('Value 1'), '1')
    await user.type(screen.getByLabelText('Unit 1'), 'mg/dL')

    await user.selectOptions(
      screen.getByLabelText('Performance status (ECOG)'),
      '1',
    )
    await user.selectOptions(screen.getByLabelText('Pregnant'), 'no')
    await user.type(
      screen.getByLabelText('Free-text notes'),
      'Looking for trials near home',
    )

    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()

    const call = fetchMock.mock.calls.find(([input]) =>
      String(input).includes('/api/v1/match'),
    )
    expect(call).toBeTruthy()
    const init = call?.[1]
    expect(init?.method).toBe('POST')
    expect(init?.headers).toMatchObject({
      'Content-Type': 'application/json',
    })
    expect(JSON.parse(String(init?.body))).toEqual({
      k: 20,
      age_years: 45,
      sex: 'female',
      conditions: ['breast cancer', 'diabetes'],
      medications: ['metformin'],
      labs: [{ name: 'creatinine', value: 1, unit: 'mg/dL' }],
      performance_status: 1,
      pregnant: false,
      notes: 'Looking for trials near home',
    })
  })

  it('renders the three verdict groups with counts and the server wording', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(
      await screen.findByRole('heading', { name: /likely eligible \(1\)/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: /possibly eligible \(1\)/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: /likely ineligible \(1\)/i }),
    ).toBeInTheDocument()

    // The server wording is repeated in every group.
    expect(screen.getAllByText(MATCH_WORDING)).toHaveLength(3)
  })

  it('expands a result into criterion lines with unknown criteria in their own group', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const card = await screen.findByRole('article', {
      name: /example therapy for breast cancer/i,
    })
    const toggle = within(card).getByRole('button', { name: 'Show criteria' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(within(card).getByText('Age')).toBeInTheDocument()
    expect(within(card).getByText('Satisfied')).toBeInTheDocument()
    expect(within(card).getByText('confidence 0.90')).toBeInTheDocument()
    expect(
      within(card).getByText(/age 45 is within 18-75/),
    ).toBeInTheDocument()

    const unknown = within(card).getByRole('region', {
      name: /unknown criteria/i,
    })
    expect(
      within(unknown).getByRole('heading', { name: 'Unknown criteria (1)' }),
    ).toBeInTheDocument()
    expect(within(unknown).getByText('Condition')).toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: 'Hide criteria' }))
    expect(within(card).queryByText('Age')).not.toBeInTheDocument()
  })

  it('passes axe with a result card expanded', async () => {
    mockApi()
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <MatchPage />
      </main>,
    )

    await fillMinimalProfile(user)
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    const card = await screen.findByRole('article', {
      name: /example therapy for breast cancer/i,
    })
    await user.click(within(card).getByRole('button', { name: 'Show criteria' }))
    expect(within(card).getByRole('button', { name: 'Hide criteria' })).toHaveAttribute(
      'aria-expanded',
      'true',
    )

    await expectNoA11yViolations(container)
  })

  it('adds and removes lab rows', async () => {
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    await user.click(screen.getByRole('button', { name: 'Add lab value' }))
    expect(screen.getByLabelText('Lab name 2')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Remove lab row 1' }))
    expect(screen.queryByLabelText('Lab name 2')).not.toBeInTheDocument()
    expect(screen.getByLabelText('Lab name 1')).toBeInTheDocument()
  })

  it('blocks submission on client-side validation errors', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.type(screen.getByLabelText('Age (years)'), '200')
    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(screen.getByRole('alert')).toHaveTextContent(
      'Age must be a whole number between 0 and 120.',
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('requires at least one profile detail', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<MatchPage />)

    await user.click(screen.getByRole('button', { name: 'Match trials' }))

    expect(screen.getByRole('alert')).toHaveTextContent(
      'Enter at least one detail',
    )
    expect(fetchMock).not.toHaveBeenCalled()
  })
})
