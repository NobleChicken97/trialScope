import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { referenceById } from '../lib/referenceTerms'
import { TermText } from './TermText'

const cancer = referenceById('cancer')!

describe('TermText', () => {
  it('keeps the exact text and turns only the term into a button', () => {
    const text = 'Adults with breast cancer.'
    const { container } = render(
      <TermText text={text} onSelect={vi.fn()} />,
    )

    expect(container.textContent).toBe(text)
    const buttons = screen.getAllByRole('button')
    expect(buttons).toHaveLength(1)
    expect(buttons[0]).toHaveTextContent('cancer')
    expect(buttons[0]).toHaveAttribute('data-term', 'cancer')
    expect(buttons[0]).toHaveAttribute(
      'aria-label',
      'Open reference: Cancer',
    )
    expect(buttons[0]).toHaveAttribute('aria-expanded', 'false')
    expect(buttons[0]).not.toHaveAttribute('aria-controls')
  })

  it('renders plain text with no buttons when nothing matches', () => {
    const text = 'Adults aged 18 to 75 years'
    const { container } = render(
      <TermText text={text} onSelect={vi.fn()} />,
    )

    expect(container.textContent).toBe(text)
    expect(screen.queryAllByRole('button')).toHaveLength(0)
  })

  it('marks every occurrence of the same term', () => {
    const text = 'Cancer, cancers and cancer again.'
    const { container } = render(
      <TermText text={text} onSelect={vi.fn()} />,
    )

    expect(container.textContent).toBe(text)
    const buttons = screen.getAllByRole('button')
    expect(buttons.map((button) => button.textContent)).toEqual([
      'Cancer',
      'cancers',
      'cancer',
    ])
    for (const button of buttons) {
      expect(button).toHaveAttribute('data-term', 'cancer')
    }
  })

  it('exposes the expanded state and panel control while selected', () => {
    render(
      <TermText
        text="Breast cancer"
        onSelect={vi.fn()}
        activeId="cancer"
      />,
    )

    const button = screen.getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(button).toHaveAttribute('aria-expanded', 'true')
    expect(button).toHaveAttribute('aria-controls', 'reference-panel')
  })

  it('reports the term and the pressed button to the caller', async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    render(<TermText text="Breast cancer" onSelect={onSelect} />)

    const button = screen.getByRole('button', {
      name: 'Open reference: Cancer',
    })
    await user.click(button)

    expect(onSelect).toHaveBeenCalledTimes(1)
    expect(onSelect).toHaveBeenCalledWith(cancer, button)
  })

  it('is keyboard reachable and activates with Enter', async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    render(<TermText text="Breast cancer" onSelect={onSelect} />)

    await user.tab()
    const button = screen.getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(button).toHaveFocus()

    await user.keyboard('{Enter}')
    expect(onSelect).toHaveBeenCalledWith(cancer, button)
  })

  it('marks only the key terms as underlined at rest', () => {
    render(
      <TermText
        text="Breast cancer with diabetes"
        onSelect={vi.fn()}
        emphasisIds={['diabetes']}
      />,
    )

    const diabetes = screen.getByRole('button', {
      name: 'Open reference: Diabetes',
    })
    expect(diabetes.className).toContain('term-link--key')
    const cancerButton = screen.getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(cancerButton.className).toBe('term-link')
  })
})
