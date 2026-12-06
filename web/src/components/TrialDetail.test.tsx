import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { jsonResponse, mockApi } from '../test/helpers'
import { TrialDetail } from './TrialDetail'

describe('TrialDetail', () => {
  it('loads the trial record and links to the registry', async () => {
    const fetchMock = mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )

    expect(screen.getByRole('dialog')).toHaveAttribute('aria-busy', 'true')

    expect(await screen.findByText(/Inclusion Criteria/)).toBeInTheDocument()
    expect(screen.getByText('Belgium')).toBeInTheDocument()
    expect(screen.getByText('18 years and older')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'View on ClinicalTrials.gov' }),
    ).toHaveAttribute('href', 'https://clinicaltrials.gov/study/NCT01234567')
    expect(fetchMock).toHaveBeenCalledTimes(1)

    await expectNoA11yViolations(container)
  })

  it('closes on Escape and on the close button', async () => {
    mockApi()
    const onClose = vi.fn()
    const user = userEvent.setup()
    render(<TrialDetail nctId="NCT01234567" onClose={onClose} />)
    await screen.findByText(/Inclusion Criteria/)

    await user.keyboard('{Escape}')
    expect(onClose).toHaveBeenCalledTimes(1)

    onClose.mockClear()
    await user.click(screen.getByRole('button', { name: 'Close trial details' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('moves focus into the dialog and traps Tab', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const close = screen.getByRole('button', { name: 'Close trial details' })
    const registry = screen.getByRole('link', {
      name: 'View on ClinicalTrials.gov',
    })
    expect(close).toHaveFocus()

    // Shift+Tab from the first focusable wraps to the last one.
    await user.tab({ shift: true })
    expect(registry).toHaveFocus()

    // Tab from the last focusable wraps back to the first one.
    await user.tab()
    expect(close).toHaveFocus()
  })

  it('shows an API error with a retry action', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: 'unknown trial: NCT99999999',
            safety: 'Informational and educational project.',
          },
          404,
        ),
      ),
    )

    render(<TrialDetail nctId="NCT99999999" onClose={vi.fn()} />)

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'unknown trial: NCT99999999',
    )
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})
