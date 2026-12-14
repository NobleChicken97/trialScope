import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import App from './App'
import { THEME_STORAGE_KEY } from './lib/theme'
import { expectNoA11yViolations } from './test/a11y'
import { mockApi } from './test/helpers'

beforeEach(() => {
  window.history.replaceState(null, '', '/')
})

afterEach(() => {
  window.localStorage.clear()
  delete document.documentElement.dataset.theme
})

describe('App', () => {
  it('renders the editorial header with nav, toggle and one honest CTA', async () => {
    mockApi()
    render(<App />)

    const header = screen.getByRole('banner')

    // The wordmark is a link home, not a second heading: the page keeps one h1.
    expect(
      within(header).getByRole('link', { name: 'TrialScope' }),
    ).toHaveClass('wordmark')
    expect(header.querySelector('h1')).toBeNull()

    const nav = within(header).getByRole('navigation', { name: 'Main' })
    const labels = within(nav)
      .getAllByRole('link')
      .map((link) => link.textContent)
    expect(labels).toEqual(['Search', 'Match', 'About', 'Info'])

    // The one filled pill is a real action, labelled for what it does.
    expect(
      within(header).getByRole('link', { name: 'Search trials' }),
    ).toHaveClass('cta-pill')
    expect(
      within(header).getByRole('button', { name: /switch to (light|dark) theme/i }),
    ).toBeInTheDocument()

    // Search is first: the compact hero's field is on the initial page.
    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Search clinical trials',
      }),
    ).toBeInTheDocument()
  })

  it('reaches the search field from the header CTA', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.click(screen.getByRole('link', { name: 'Search trials' }))

    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Search clinical trials',
      }),
    ).toBeInTheDocument()
  })

  it('shows the safety banner', async () => {
    mockApi()
    render(<App />)

    expect(screen.getByRole('note', { name: 'Safety notice' })).toHaveTextContent(
      'Not a medical device and not medical advice',
    )
  })

  it('submits a search with Enter and announces the result count', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )

    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()

    const count = screen.getByText(/1 result for/)
    expect(count).toHaveTextContent('1 result for “breast cancer” in 7 ms')
    expect(count).toHaveAttribute('aria-live', 'polite')

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(searchCalls.length).toBeGreaterThan(0)
    const lastSearch = searchCalls[searchCalls.length - 1]
    expect(lastSearch).toContain('q=breast+cancer')
    expect(lastSearch).toContain('k=10')
  })

  it('opens the trial detail dialog from a result', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    await user.click(
      await screen.findByRole('button', { name: 'View trial brief' }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: /example therapy/i,
    })
    expect(dialog).toBeInTheDocument()
    expect(
      await screen.findByText(/Inclusion Criteria/),
    ).toBeInTheDocument()
  })

  it('passes axe on the full page with search results', async () => {
    mockApi()
    const user = userEvent.setup()
    const { container } = render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    await screen.findByRole('heading', { name: /example therapy/i })

    await expectNoA11yViolations(container)
  })

  it('passes axe with the trial detail dialog open', async () => {
    mockApi()
    const user = userEvent.setup()
    const { container } = render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    await user.click(
      await screen.findByRole('button', { name: 'View trial brief' }),
    )
    await screen.findByText(/Inclusion Criteria/)

    await expectNoA11yViolations(container)
  })

  it('makes the skip link the first tab stop', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.tab()

    const skip = screen.getByRole('link', { name: 'Skip to main content' })
    expect(skip).toHaveFocus()
    expect(skip).toHaveAttribute('href', '#main')
    expect(document.getElementById('main')).toHaveAttribute('tabindex', '-1')
  })

  it('closes the dialog on Escape and returns focus to the trigger', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    const trigger = await screen.findByRole('button', {
      name: 'View trial brief',
    })
    await user.click(trigger)
    await screen.findByRole('dialog')
    await screen.findByText(/Inclusion Criteria/)

    await user.keyboard('{Escape}')

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(trigger).toHaveFocus()
  })

  it('navigates between search, match, about and info', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    const nav = screen.getByRole('navigation', { name: 'Main' })

    await user.click(within(nav).getByRole('link', { name: 'Match' }))
    expect(
      await screen.findByRole('heading', { name: /match a profile to trials/i }),
    ).toBeInTheDocument()
    expect(within(nav).getByRole('link', { name: 'Match' })).toHaveAttribute(
      'aria-current',
      'page',
    )
    // The URL is a clean path and the tab metadata follows the route.
    expect(window.location.pathname).toBe('/match')
    expect(window.location.hash).toBe('')
    expect(document.title).toBe('Check trial eligibility - TrialScope')
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe('https://trialscope.noblechicken.me/match')

    await user.click(within(nav).getByRole('link', { name: 'About' }))
    expect(
      await screen.findByRole('heading', { name: /about trialscope/i }),
    ).toBeInTheDocument()
    expect(window.location.pathname).toBe('/about')
    expect(document.title).toBe('How TrialScope works - TrialScope')

    await user.click(within(nav).getByRole('link', { name: 'Info' }))
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Data and statistics',
      }),
    ).toBeInTheDocument()
    expect(window.location.pathname).toBe('/info')
    expect(within(nav).getByRole('link', { name: 'Info' })).toHaveAttribute(
      'aria-current',
      'page',
    )
    expect(document.title).toBe('Data and statistics - TrialScope')
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe('https://trialscope.noblechicken.me/info')

    await user.click(within(nav).getByRole('link', { name: 'Search' }))
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Search clinical trials',
      }),
    ).toBeInTheDocument()
    expect(window.location.pathname).toBe('/')
    expect(document.title).toBe(
      'TrialScope - Search clinical trials and check eligibility',
    )
  })

  it('serves the glossary from the footer without changing the nav', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    const nav = screen.getByRole('navigation', { name: 'Main' })
    const navLabels = () =>
      within(nav)
        .getAllByRole('link')
        .map((link) => link.textContent)
    expect(navLabels()).toEqual(['Search', 'Match', 'About', 'Info'])

    await user.click(
      screen.getByRole('link', { name: 'Reference glossary' }),
    )

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Glossary of trial and health terms',
      }),
    ).toBeInTheDocument()
    expect(window.location.pathname).toBe('/glossary')
    expect(document.title).toBe(
      'Glossary of trial and health terms - TrialScope',
    )
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe('https://trialscope.noblechicken.me/glossary')

    // The glossary is not a nav item, so every nav link stays inactive.
    expect(navLabels()).toEqual(['Search', 'Match', 'About', 'Info'])
    for (const link of within(nav).getAllByRole('link')) {
      expect(link).not.toHaveAttribute('aria-current')
    }

    // The safety statement and the rest of the footer survive the route.
    expect(screen.getByRole('note', { name: 'Safety notice' })).toHaveTextContent(
      'Not a medical device and not medical advice',
    )
    expect(
      screen.getByText(/TrialScope \/ ClinicalTrials.gov/),
    ).toBeInTheDocument()
  })

  it('renders /glossary on a direct load', async () => {
    window.history.replaceState(null, '', '/glossary')
    render(<App />)

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Glossary of trial and health terms',
      }),
    ).toBeInTheDocument()
    expect(screen.getByRole('navigation', { name: 'Main' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Reference glossary' })).toHaveAttribute(
      'href',
      '/glossary',
    )
    expect(document.title).toBe(
      'Glossary of trial and health terms - TrialScope',
    )
  })

  it('renders /info on a direct load', async () => {
    window.history.replaceState(null, '', '/info')
    mockApi()
    render(<App />)

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Data and statistics',
      }),
    ).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Info' })).toHaveAttribute(
      'aria-current',
      'page',
    )
    expect(document.title).toBe('Data and statistics - TrialScope')
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe('https://trialscope.noblechicken.me/info')
    expect(await screen.findByRole('heading', { name: 'Index statistics' }))
      .toBeInTheDocument()
  })

  it('keeps a route link a real anchor and intercepts plain clicks', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)
    const nav = screen.getByRole('navigation', { name: 'Main' })
    const searchLink = within(nav).getByRole('link', { name: 'Search' })

    // Href stays on the element: middle-click, copy-link and no-JS all work.
    expect(searchLink).toHaveAttribute('href', '/')

    await user.click(within(nav).getByRole('link', { name: 'About' }))
    await screen.findByRole('heading', { name: /about trialscope/i })
    expect(window.location.pathname).toBe('/about')

    await user.click(within(nav).getByRole('link', { name: 'Match' }))
    await screen.findByRole('heading', { name: /match a profile to trials/i })
    expect(window.location.pathname).toBe('/match')
    // No reload happened: the single app shell still owns the page.
    expect(document.querySelectorAll('header.site-header')).toHaveLength(1)
  })

  it('keeps one active theme-color tag that follows the toggle', async () => {
    document.head.innerHTML = [
      '<meta name="theme-color" content="#0a0a0c" media="(prefers-color-scheme: dark)" />',
      '<meta name="theme-color" content="#f4f1e9" media="(prefers-color-scheme: light)" />',
    ].join('')
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    const active = () =>
      document.head.querySelector<HTMLMetaElement>('meta[name="theme-color"]')
    expect(document.head.querySelectorAll('meta[name="theme-color"]')).toHaveLength(
      1,
    )
    expect(active()?.content).toBe('#0a0a0c')
    expect(active()?.hasAttribute('media')).toBe(false)

    await user.click(
      screen.getByRole('button', { name: /switch to light theme/i }),
    )

    expect(active()?.content).toBe('#f4f1e9')
    expect(document.head.querySelectorAll('meta[name="theme-color"]')).toHaveLength(
      1,
    )
  })

  it('restores the previous and next page on back and forward', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)
    const nav = screen.getByRole('navigation', { name: 'Main' })

    await user.click(within(nav).getByRole('link', { name: 'Match' }))
    await screen.findByRole('heading', { name: /match a profile to trials/i })
    await user.click(within(nav).getByRole('link', { name: 'About' }))
    await screen.findByRole('heading', { name: /about trialscope/i })

    window.history.back()
    expect(
      await screen.findByRole('heading', { name: /match a profile to trials/i }),
    ).toBeInTheDocument()

    window.history.forward()
    expect(
      await screen.findByRole('heading', { name: /about trialscope/i }),
    ).toBeInTheDocument()
  })

  it.each(['dark', 'light'] as const)(
    'passes axe on the redesigned search page in the %s theme',
    async (theme) => {
      window.localStorage.setItem(THEME_STORAGE_KEY, theme)
      mockApi()
      const { container } = render(<App />)

      // ThemeToggle applies the saved choice on mount, the same attribute
      // tokens.css keys off in the browser.
      expect(document.documentElement.dataset.theme).toBe(theme)
      expect(
        await screen.findByRole('heading', {
          level: 1,
          name: 'Search clinical trials',
        }),
      ).toBeInTheDocument()

      await expectNoA11yViolations(container)
    },
  )

  it('exposes a skip link whose target is the main landmark', () => {
    mockApi()
    render(<App />)

    const skip = screen.getByRole('link', { name: 'Skip to main content' })
    expect(skip).toHaveAttribute('href', '#main')
    expect(document.getElementById('main')).toHaveAttribute('tabindex', '-1')
  })

  it('moves focus to the new h1 on a client-side route change', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.click(screen.getByRole('link', { name: 'About' }))

    const heading = await screen.findByRole('heading', {
      level: 1,
      name: 'About TrialScope',
    })
    expect(document.activeElement).toBe(heading)
    expect(heading).toHaveAttribute('tabindex', '-1')
  })

  it('does not steal focus on the initial render', () => {
    mockApi()
    render(<App />)

    expect(document.activeElement).toBe(document.body)
  })
})
