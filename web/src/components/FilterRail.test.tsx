import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mockApi } from '../test/helpers'
import { SearchPage } from './SearchPage'

/**
 * The phone/tablet disclosure of the filter rail (design track T12).
 *
 * jsdom reports no `matchMedia`, which the page reads as "start open", so the
 * desktop default is covered in SearchPage.test.tsx. Here `matchMedia` is
 * stubbed to report a narrow viewport, the way a phone boots. jsdom also has
 * no layout, so the stylesheet contract is asserted against the shipped CSS,
 * following `styles/searchLayout.test.ts`.
 */
const here = dirname(fileURLToPath(import.meta.url))
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const desktopCss = indexCss.slice(
  indexCss.indexOf('@media (min-width: 1024px)'),
)

/** A `matchMedia` that answers the same way for every query. */
function stubMatchMedia(matches: boolean) {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(() => false),
    })),
  )
}

/** The rail toggle, whose accessible name carries the active count. */
function railToggle() {
  return screen.getByRole('button', {
    name: /^Filters (No filters active|\d+ active)$/,
  })
}

describe('SearchPage filter rail disclosure below 1024px', () => {
  beforeEach(() => {
    stubMatchMedia(false)
  })

  it('starts collapsed and keeps every control mounted', async () => {
    mockApi()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const toggle = railToggle()
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(toggle).toHaveAttribute('aria-controls', 'filter-rail-body')
    expect(toggle.closest('.filter-rail')).toHaveAttribute('data-open', 'false')
    expect(screen.getByText('No filters active')).toBeInTheDocument()

    // Collapsed by CSS, not unmounted: the desktop rail and the tests still
    // find the same controls in the same order.
    const body = document.getElementById('filter-rail-body')
    expect(body).not.toBeNull()
    expect(body).toContainElement(screen.getByLabelText('Status'))
    expect(body).toContainElement(screen.getByLabelText('Rerank results'))
    expect(body).toContainElement(
      screen.getByRole('button', { name: 'Copy link' }),
    )
  })

  it('opens and closes from the toggle without moving focus', async () => {
    mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const toggle = railToggle()
    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(toggle.closest('.filter-rail')).toHaveAttribute('data-open', 'true')
    expect(toggle).toHaveFocus()

    await user.click(toggle)

    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(toggle).toHaveFocus()
  })

  it('reports the active count and stays open while filters change', async () => {
    mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const toggle = railToggle()
    await user.click(toggle)

    await user.selectOptions(screen.getByLabelText('Status'), 'RECRUITING')
    await user.selectOptions(screen.getByLabelText('Phase'), 'PHASE3')

    expect(screen.getByText('2 active')).toBeInTheDocument()
    // A filter change is not a text search: the rail must not fold away
    // while the reader is still setting it.
    expect(toggle).toHaveAttribute('aria-expanded', 'true')

    await user.selectOptions(screen.getByLabelText('Country'), 'United States')
    await user.type(screen.getByLabelText('Age (years)'), '40')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    expect(screen.getByText('5 active')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Clear filters' }))
    expect(screen.getByText('No filters active')).toBeInTheDocument()

    // Advanced switches count too, and clearing the filters does not reset
    // them (the existing contract of Clear filters).
    await user.click(screen.getByLabelText('Rerank results'))
    await user.click(screen.getByLabelText('Expand query'))
    expect(screen.getByText('2 active')).toBeInTheDocument()
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
  })

  it('folds the rail after a text search so results sit under the query', async () => {
    mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const toggle = railToggle()
    await user.click(toggle)
    expect(toggle).toHaveAttribute('aria-expanded', 'true')

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))

    await waitFor(() =>
      expect(toggle).toHaveAttribute('aria-expanded', 'false'),
    )
    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
  })

  it('folds again on the next search, not on the refill in between', async () => {
    mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const toggle = railToggle()
    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'diabetes',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })
    await waitFor(() =>
      expect(toggle).toHaveAttribute('aria-expanded', 'false'),
    )

    // The reader who opens the rail to refine keeps it open until the next
    // text search, which folds it again.
    await user.click(toggle)
    await user.selectOptions(screen.getByLabelText('Status'), 'RECRUITING')
    expect(toggle).toHaveAttribute('aria-expanded', 'true')

    await user.click(screen.getByRole('button', { name: 'Search' }))
    await waitFor(() =>
      expect(toggle).toHaveAttribute('aria-expanded', 'false'),
    )
  })
})

describe('filter rail disclosure stylesheet contract', () => {
  it('collapses the body below 1024px and unwraps it on the desktop rail', () => {
    expect(indexCss).toMatch(/\.filter-rail__body\s*\{[^}]*display:\s*none/s)
    expect(indexCss).toMatch(
      /\.filter-rail\[data-open='true'\]\s+\.filter-rail__body\s*\{[^}]*display:\s*grid/s,
    )
    expect(indexCss).toMatch(
      /\.filter-rail\[data-open='false'\]\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
    // Desktop: the toggle is hidden and the wrapper keeps the rail's own grid
    // placement, so the column does not move.
    expect(desktopCss).toMatch(
      /\.filter-rail__toggle\s*\{[^}]*display:\s*none/s,
    )
    expect(desktopCss).toMatch(
      /\.filter-rail\[data-open\]\s+\.filter-rail__body\s*\{[^}]*display:\s*contents/s,
    )
  })
})
