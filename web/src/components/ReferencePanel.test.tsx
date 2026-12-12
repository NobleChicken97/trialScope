import { useState } from 'react'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { referenceById } from '../lib/referenceTerms'
import type { ReferenceTerm } from '../lib/referenceTerms'
import { ReferencePanel } from './ReferencePanel'

const diabetes = referenceById('diabetes')!
const hba1c = referenceById('hba1c')!

/** Minimal owner that swaps the panel term the way the trial sheet does. */
function SwappingPanel({ initial }: { initial: ReferenceTerm }) {
  const [term, setTerm] = useState(initial)
  return (
    <ReferencePanel
      term={term}
      onClose={vi.fn()}
      onSelectTerm={setTerm}
    />
  )
}

describe('ReferencePanel', () => {
  it('shows the term, definition, source, related web and disclaimer', () => {
    render(
      <ReferencePanel
        term={diabetes}
        onClose={vi.fn()}
        onSelectTerm={vi.fn()}
      />,
    )

    expect(
      screen.getByText('REFERENCE / GENERAL INFORMATION'),
    ).toBeInTheDocument()
    const heading = screen.getByRole('heading', { name: 'Diabetes' })
    expect(heading).toHaveFocus()
    expect(
      screen.getByText(/blood glucose \(sugar\) is too high/i),
    ).toBeInTheDocument()

    const source = screen.getByRole('link', { name: /MedlinePlus \(NLM\)/ })
    expect(source).toHaveAttribute('href', diabetes.url)
    expect(source).toHaveAttribute('target', '_blank')
    expect(source).toHaveAttribute('rel', 'noreferrer noopener')

    expect(screen.getByText('Related terms')).toBeInTheDocument()
    expect(
      screen.getByRole('button', {
        name: 'Medicines that affect glucose control',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'HbA1c' }),
    ).toBeInTheDocument()

    expect(
      screen.getByRole('link', { name: 'Search trials for Diabetes' }),
    ).toHaveAttribute('href', '/search#q=Diabetes')

    expect(
      screen.getByText(
        'General reference, not medical advice. The study team decides how a criterion applies.',
      ),
    ).toBeInTheDocument()
  })

  it('is a non-modal labelled region with a panel id', () => {
    render(
      <ReferencePanel
        term={diabetes}
        onClose={vi.fn()}
        onSelectTerm={vi.fn()}
      />,
    )

    const panel = screen.getByRole('region', {
      name: 'Reference definition',
    })
    expect(panel).toHaveAttribute('id', 'reference-panel')
    expect(panel).toHaveAttribute('tabindex', '-1')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('reports a related term instead of navigating itself', async () => {
    const user = userEvent.setup()
    const onSelectTerm = vi.fn()
    render(
      <ReferencePanel
        term={diabetes}
        onClose={vi.fn()}
        onSelectTerm={onSelectTerm}
      />,
    )

    await user.click(screen.getByRole('button', { name: 'HbA1c' }))
    expect(onSelectTerm).toHaveBeenCalledWith(hba1c)
  })

  it('swaps content and moves focus to the new heading', async () => {
    const user = userEvent.setup()
    render(<SwappingPanel initial={diabetes} />)

    await user.click(screen.getByRole('button', { name: 'HbA1c' }))

    expect(
      screen.getByRole('heading', { name: 'HbA1c' }),
    ).toHaveFocus()
    expect(
      screen.getByText(/average blood glucose over the past 2 to 3 months/i),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/blood glucose \(sugar\) is too high/i),
    ).not.toBeInTheDocument()
  })

  it('closes on Escape, returns focus, and keeps the event from the dialog', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onReturnFocus = vi.fn()
    const onParentKeyDown = vi.fn()
    render(
      <div onKeyDown={onParentKeyDown}>
        <ReferencePanel
          term={diabetes}
          onClose={onClose}
          onSelectTerm={vi.fn()}
          onReturnFocus={onReturnFocus}
        />
      </div>,
    )

    await user.keyboard('{Escape}')

    expect(onClose).toHaveBeenCalledTimes(1)
    expect(onReturnFocus).toHaveBeenCalledTimes(1)
    expect(onParentKeyDown).not.toHaveBeenCalled()
  })

  it('closes from the close button and returns focus', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onReturnFocus = vi.fn()
    render(
      <ReferencePanel
        term={diabetes}
        onClose={onClose}
        onSelectTerm={vi.fn()}
        onReturnFocus={onReturnFocus}
      />,
    )

    await user.click(screen.getByRole('button', { name: 'Close reference' }))
    expect(onClose).toHaveBeenCalledTimes(1)
    expect(onReturnFocus).toHaveBeenCalledTimes(1)
  })

  it('skips related ids that are not in the curated vocabulary', () => {
    const withUnknown: ReferenceTerm = {
      ...diabetes,
      related: ['not-a-term', 'hba1c'],
    }
    render(
      <ReferencePanel
        term={withUnknown}
        onClose={vi.fn()}
        onSelectTerm={vi.fn()}
      />,
    )

    expect(screen.getAllByRole('button')).toHaveLength(2)
    expect(
      screen.getByRole('button', { name: 'HbA1c' }),
    ).toBeInTheDocument()
  })

  it('omits the related block when a term has no related entries', () => {
    render(
      <ReferencePanel
        term={referenceById('hiv')!}
        onClose={vi.fn()}
        onSelectTerm={vi.fn()}
      />,
    )

    expect(screen.queryByText('Related terms')).not.toBeInTheDocument()
  })
})
