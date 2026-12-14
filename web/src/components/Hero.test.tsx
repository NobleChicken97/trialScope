import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  HERO_EYEBROW,
  HERO_LEDE,
  HERO_LINE_ONE,
  HERO_LINE_TWO,
  HERO_STATS,
} from '../lib/heroCopy'
import { expectNoA11yViolations } from '../test/a11y'
import { Hero } from './Hero'

/**
 * Structural contracts for the hero. jsdom cannot measure layout, so the
 * two-line headline is asserted as two block-level line elements inside one
 * h1 (the CSS `display: block` is the line break), and the responsive
 * behaviour is asserted against the stylesheet in styles/layout.test.ts.
 */

function renderHero(onSearch: () => void = vi.fn()) {
  return render(
    <main>
      <Hero onSearch={onSearch} />
    </main>,
  )
}

afterEach(() => {
  delete document.documentElement.dataset.theme
})

describe('Hero', () => {
  it('renders one h1 split into exactly two structural lines', () => {
    renderHero()

    const heading = screen.getByRole('heading', { level: 1 })
    expect(heading).toHaveTextContent(`${HERO_LINE_ONE} ${HERO_LINE_TWO}`)
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)

    const lines = heading.querySelectorAll('.hero__line')
    expect(lines).toHaveLength(2)
    expect(lines[0]).toHaveTextContent(HERO_LINE_ONE)
    expect(lines[1]).toHaveTextContent(HERO_LINE_TWO)
  })

  it('states the corpus facts in the eyebrow and keeps the lede under 20 words', () => {
    const { container } = renderHero()

    const eyebrow = container.querySelector('.hero__eyebrow')
    expect(eyebrow).toHaveTextContent(HERO_EYEBROW)

    const lede = screen.getByText(HERO_LEDE)
    const words = (lede.textContent ?? '').trim().split(/\s+/)
    expect(words.length).toBeGreaterThan(5)
    expect(words.length).toBeLessThanOrEqual(20)
  })

  it('renders exactly four measured stats with their captions', () => {
    const { container } = renderHero()

    const strip = container.querySelector('.stat-strip')
    expect(strip).not.toBeNull()
    const items = strip!.querySelectorAll('.stat-strip__item')
    expect(items).toHaveLength(4)

    HERO_STATS.forEach((stat, index) => {
      expect(items[index].querySelector('dt')).toHaveTextContent(stat.label)
      expect(items[index].querySelector('dd')).toHaveTextContent(stat.value)
    })
  })

  it('offers one primary CTA and one secondary link', async () => {
    const onSearch = vi.fn()
    const user = userEvent.setup()
    const { container } = renderHero(onSearch)

    expect(container.querySelectorAll('.hero__actions > *')).toHaveLength(2)
    expect(
      screen.getByRole('link', { name: 'How it works' }),
    ).toHaveAttribute('href', '/about')

    await user.click(screen.getByRole('button', { name: 'Search trials' }))
    expect(onSearch).toHaveBeenCalledTimes(1)
  })

  it('draws the pipeline as a real labelled SVG with an accessible name and desc', () => {
    const { container } = renderHero()

    const diagrams = container.querySelectorAll('.pipeline-diagram')
    expect(diagrams).toHaveLength(2)

    for (const diagram of diagrams) {
      expect(diagram).toHaveAttribute('role', 'img')
      expect(diagram).toHaveAccessibleName(/TrialScope query pipeline/i)
      expect(diagram.querySelector('title')).toBeNull()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/index/i)
    }

    const wide = container.querySelector('.pipeline--wide')!
    expect(wide).toHaveAccessibleName('TrialScope query pipeline')
    expect(wide.querySelector('.pipeline-fine')).not.toBeNull()
    expect(wide.querySelectorAll('text').length).toBeGreaterThan(10)

    const narrow = container.querySelector('.pipeline--narrow')!
    // Fine print is omitted, not shrunk, on the compact drawing.
    expect(narrow.querySelector('.pipeline-fine')).toBeNull()
    expect(narrow).toHaveAccessibleName(/compact/i)
  })

  it.each(['dark', 'light'] as const)(
    'passes axe in the %s theme',
    async (theme) => {
      document.documentElement.dataset.theme = theme
      const { container } = renderHero()
      await expectNoA11yViolations(container)
    },
  )
})
