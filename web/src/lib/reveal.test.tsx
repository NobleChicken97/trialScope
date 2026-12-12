import { render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { observeReveals, useReveal } from './reveal'

type IOCallback = (
  entries: Array<{ isIntersecting: boolean; target: Element }>,
) => void

class FakeObserver {
  static callback: IOCallback | null = null
  observe = vi.fn()
  unobserve = vi.fn()
  disconnect = vi.fn()
  constructor(callback: IOCallback) {
    FakeObserver.callback = callback
  }
}

function RevealPage() {
  useReveal([])
  return (
    <>
      <p data-reveal="">Editorial block</p>
      <figure data-reveal="draw">Schematic</figure>
      <section data-reveal="rule">Stat band</section>
    </>
  )
}

afterEach(() => {
  FakeObserver.callback = null
  document.documentElement.classList.remove('reveal-ready')
})

describe('scroll reveal', () => {
  it('reveals everything immediately when IntersectionObserver is absent', () => {
    expect(typeof IntersectionObserver).toBe('undefined')

    const { container } = render(<RevealPage />)

    for (const element of container.querySelectorAll('[data-reveal]')) {
      expect(element).toHaveClass('is-inview')
    }
    // No observer means no armed hidden state: a no-JS or jsdom reader
    // never gets opacity: 0.
    expect(document.documentElement).not.toHaveClass('reveal-ready')
  })

  it('arms the hidden state and reveals each element on intersection', () => {
    vi.stubGlobal('IntersectionObserver', FakeObserver)

    const { container } = render(<RevealPage />)
    const block = container.querySelector('[data-reveal=""]')
    const schematic = container.querySelector('[data-reveal="draw"]')

    expect(document.documentElement).toHaveClass('reveal-ready')
    expect(block).not.toHaveClass('is-inview')

    FakeObserver.callback?.([{ isIntersecting: true, target: block! }])
    expect(block).toHaveClass('is-inview')
    expect(schematic).not.toHaveClass('is-inview')

    FakeObserver.callback?.([{ isIntersecting: true, target: schematic! }])
    expect(schematic).toHaveClass('is-inview')
  })

  it('returns a disconnect cleanup and skips already revealed elements', () => {
    vi.stubGlobal('IntersectionObserver', FakeObserver)
    const block = document.createElement('p')
    block.setAttribute('data-reveal', '')
    block.classList.add('is-inview')
    document.body.append(block)

    const cleanup = observeReveals(document)
    expect(FakeObserver.callback).toBeNull()
    cleanup()

    block.remove()
  })
})
