import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { MatchEntry } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { matchResponse } from '../test/helpers'
import { MatchResultCard } from './MatchResultCard'

const entry: MatchEntry = matchResponse.likely_eligible[0]

/** The card uses an h3, so give axe a complete heading outline. */
function renderCard(item: MatchEntry = entry) {
  return render(
    <main>
      <h1>Match results</h1>
      <h2>Likely eligible</h2>
      <MatchResultCard entry={item} />
    </main>,
  )
}

describe('MatchResultCard', () => {
  it('wires aria-expanded and aria-controls to the criteria panel', async () => {
    const user = userEvent.setup()
    renderCard()

    const toggle = screen.getByRole('button', { name: 'Show criteria' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(toggle).not.toHaveAttribute('aria-controls')

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    const panelId = toggle.getAttribute('aria-controls')
    expect(panelId).toBeTruthy()
    const panel = document.getElementById(panelId as string)
    expect(panel).toBeInTheDocument()
    expect(within(panel as HTMLElement).getByText('Criteria evaluated')).toBeInTheDocument()
  })

  it('opens the trial sheet from the card when a handler is provided', async () => {
    const user = userEvent.setup()
    const onOpenTrial = vi.fn()
    render(
      <main>
        <h1>Match results</h1>
        <h2>Likely eligible</h2>
        <MatchResultCard entry={entry} onOpenTrial={onOpenTrial} />
      </main>,
    )

    await user.click(screen.getByRole('button', { name: 'View trial brief' }))
    expect(onOpenTrial).toHaveBeenCalledWith(entry.nct_id)
  })

  it('passes axe collapsed and expanded', async () => {
    const user = userEvent.setup()
    const { container } = renderCard()

    await expectNoA11yViolations(container)

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))
    await expectNoA11yViolations(container)
  })

  it('passes axe when no criterion could be decided', async () => {
    const user = userEvent.setup()
    const unknownOnly: MatchEntry = {
      ...entry,
      explanation: [
        {
          line: '#9 [Other] Unknown (confidence 0.50, profile field none): not enough information',
          text: 'Not enough information was provided',
          kind: 'other',
        },
      ],
    }
    const { container } = renderCard(unknownOnly)

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))
    expect(screen.getByText('No criterion could be decided.')).toBeInTheDocument()
    await expectNoA11yViolations(container)
  })

  it('shows the structured kind badge and criterion text', async () => {
    const user = userEvent.setup()
    renderCard()

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))

    expect(screen.getByText('Age')).toBeInTheDocument()
    expect(screen.getByText('Age between 18 and 75 years')).toBeInTheDocument()
    expect(screen.getByText('Condition')).toBeInTheDocument()
    expect(screen.getByText('Diagnosis of breast cancer')).toBeInTheDocument()
    // The rendered evaluation line is still shown beside the criterion.
    expect(screen.getByText(/age 45 is within 18-75/)).toBeInTheDocument()
  })

  it('truncates long criterion text and expands it', async () => {
    const user = userEvent.setup()
    const longText =
      'A very long criterion text that keeps going well past the display limit so the card has to truncate it and offer an expand control to the reader'
    const longEntry: MatchEntry = {
      ...entry,
      explanation: [
        {
          line: '#5 [Age] Satisfied (confidence 0.90, profile field age): age 45 is within 18-75',
          text: longText,
          kind: 'age',
        },
      ],
    }
    const { container } = renderCard(longEntry)

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))
    expect(screen.queryByText(longText)).not.toBeInTheDocument()

    const expand = screen.getByRole('button', { name: 'Show full text' })
    expect(expand).toHaveAttribute('aria-expanded', 'false')
    await user.click(expand)

    expect(expand).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText(longText)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Show less' })).toBeInTheDocument()
    await expectNoA11yViolations(container)
  })

  it('shows the brief sentence, facts, chips and three counts', () => {
    renderCard()

    expect(
      screen.getByText(
        'A recruiting phase 2 interventional trial for Breast cancer. ' +
          '240 participants; ran Jan 2020 to Dec 2024; 2 countries.',
      ),
    ).toBeInTheDocument()

    const facts = screen.getByText('Started').closest('dl') as HTMLElement
    expect(facts).toHaveTextContent('Jan 2020')
    expect(facts).toHaveTextContent('Dec 2024')
    expect(facts).toHaveTextContent('240')
    expect(facts).toHaveTextContent('2 countries')

    expect(screen.getByText('Satisfied')).toBeInTheDocument()
    expect(screen.getByText('Violated')).toBeInTheDocument()
    expect(screen.getByText('Unknown')).toBeInTheDocument()
    expect(
      screen.getByRole('list', { name: 'Conditions' }),
    ).toHaveTextContent('Breast cancer')
  })

  it('renders the earlier card when the entry carries no brief', async () => {
    const user = userEvent.setup()
    const { container } = renderCard({ ...entry, brief: null })

    expect(screen.queryByText('Satisfied')).not.toBeInTheDocument()
    expect(screen.getByText('Violated')).toBeInTheDocument()
    expect(screen.getByText('Unknown')).toBeInTheDocument()
    expect(container.querySelector('.fact-strip')).toBeNull()
    expect(screen.queryByRole('list', { name: 'Conditions' })).toBeNull()

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))
    expect(screen.getByText('Age between 18 and 75 years')).toBeInTheDocument()
  })
})
