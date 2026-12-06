import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'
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
        '#9 [Other] Unknown (confidence 0.50, profile field none): not enough information',
      ],
    }
    const { container } = renderCard(unknownOnly)

    await user.click(screen.getByRole('button', { name: 'Show criteria' }))
    expect(screen.getByText('No criterion could be decided.')).toBeInTheDocument()
    await expectNoA11yViolations(container)
  })
})
