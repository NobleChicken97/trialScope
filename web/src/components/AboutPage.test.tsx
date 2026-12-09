import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { AboutPage } from './AboutPage'

describe('AboutPage', () => {
  it('renders the independence statement', () => {
    render(<AboutPage />)

    expect(
      screen.getByText(/not affiliated with any company or sponsor/i),
    ).toBeInTheDocument()
  })

  it('states the safety disclaimer and attributes the data', () => {
    render(<AboutPage />)

    expect(
      screen.getByText(/not a medical device and not medical advice/i),
    ).toBeInTheDocument()
    const registryLinks = screen.getAllByRole('link', {
      name: 'ClinicalTrials.gov',
    })
    expect(registryLinks.length).toBeGreaterThan(0)
    for (const link of registryLinks) {
      expect(link).toHaveAttribute('href', 'https://clinicaltrials.gov/')
    }
    expect(
      screen.getByText(/U\.S\. National Library of Medicine/),
    ).toBeInTheDocument()
  })

  it('passes axe', async () => {
    const { container } = render(
      <main>
        <AboutPage />
      </main>,
    )

    await expectNoA11yViolations(container)
  })

  it('summarizes the limitations', () => {
    render(<AboutPage />)

    expect(screen.getByRole('heading', { name: 'Limitations' })).toBeInTheDocument()
    expect(screen.getByText(/never dropped/i)).toBeInTheDocument()
  })

  it('shows the architecture diagram', () => {
    render(<AboutPage />)

    expect(
      screen.getByRole('img', { name: /TrialScope architecture/i }),
    ).toBeInTheDocument()
  })

  it('lists every benchmark with its value and source', () => {
    render(<AboutPage />)

    const table = screen.getByRole('table', {
      name: /measured benchmarks/i,
    })
    // Header row plus one row per benchmark.
    expect(within(table).getAllByRole('row')).toHaveLength(11)
    expect(
      within(table).getByRole('rowheader', { name: 'nfcorpus' }),
    ).toBeInTheDocument()
    expect(
      within(table).getAllByRole('rowheader', { name: 'scifact' }),
    ).toHaveLength(2)
    expect(within(table).getByText('0.3091')).toBeInTheDocument()
    expect(within(table).getByText('0.3218 (Lucene BM25)')).toBeInTheDocument()
    expect(
      within(table).getByText('+0.0339 +/- 0.0266 (t = 2.85)'),
    ).toBeInTheDocument()
    expect(within(table).getByText('102 MB / 469 MB')).toBeInTheDocument()
    expect(
      within(table).getAllByText('docs/benchmarks/ours-vs-lucene.md'),
    ).toHaveLength(2)
    expect(within(table).getByText('docs/logs/CP19-v2.md')).toBeInTheDocument()
  })
})
