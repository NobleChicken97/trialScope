import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { SearchResult } from '../api'
import { SNAPSHOT_DATE } from '../lib/siteFacts'
import { expectNoA11yViolations } from '../test/a11y'
import { SAFETY, searchResponse } from '../test/helpers'
import { PrintableComparison } from './PrintableComparison'

const AUTHORITY_SENTENCE =
  'The official registry entry and the trial contact are the authority for any trial.'

const PRINT_LINE =
  'Informational only — not medical advice. Confirm with the study team or the official registry entry before enrolling.'

const briefed = searchResponse.results[0]

/** The same trial as an older server sends it: no brief at all. */
const unbriefed: SearchResult = {
  ...briefed,
  nct_id: 'NCT02345678',
  title: 'A study without a brief',
  brief: null,
}

function renderComparison(results: SearchResult[] = [briefed, unbriefed]) {
  return render(
    <main>
      <h1>Search</h1>
      <PrintableComparison results={results} safety={SAFETY} />
    </main>,
  )
}

describe('PrintableComparison', () => {
  it('renders the header, generated date and snapshot source line', () => {
    const { container } = renderComparison()

    expect(
      screen.getByRole('heading', { name: 'TrialScope trial comparison' }),
    ).toBeInTheDocument()
    expect(screen.getByText(/Generated \d+ \w{3} \d{4}/)).toBeInTheDocument()
    expect(container.textContent).toContain(
      `Data from ClinicalTrials.gov · Registry snapshot ${SNAPSHOT_DATE}`,
    )
    // Plain headings only: no ids to collide with anything on screen.
    expect(container.querySelectorAll('[id]')).toHaveLength(0)
    // Paper carries no controls.
    expect(screen.queryAllByRole('button')).toHaveLength(0)
    expect(container.querySelectorAll('button, input')).toHaveLength(0)
  })

  it('prints the brief facts for a briefed trial', () => {
    const { container } = renderComparison([briefed])

    expect(
      screen.getByRole('heading', {
        name: 'A study of example therapy for breast cancer',
      }),
    ).toBeInTheDocument()
    const link = screen.getByRole('link', { name: 'NCT01234567' })
    expect(link).toHaveAttribute(
      'href',
      'https://clinicaltrials.gov/study/NCT01234567',
    )

    for (const text of [
      'Recruiting',
      'Phase 2',
      'Interventional',
      'Breast cancer',
      'Example therapy',
      '1,234',
      'Aug 2019',
      'Jul 2021',
      '1 Nov 2026',
      'United States',
      '18+',
      'All sexes',
      'No',
      '12 inclusion · 3 exclusion · 1 low confidence',
      'Overall survival',
    ]) {
      expect(container.textContent).toContain(text)
    }
    // Parser counts are labelled as such, never as an eligibility verdict.
    expect(screen.getByText('Parsed criteria (parser counts)')).toBeInTheDocument()
    expect(container.textContent).not.toMatch(/\bscore\b/i)
    expect(container.textContent).not.toMatch(/winner/i)
  })

  it('falls back to result-level fields and Not reported without a brief', () => {
    renderComparison()

    const heading = screen.getByRole('heading', {
      name: 'A study without a brief',
    })
    const section = heading.closest('section') as HTMLElement
    expect(
      within(section).getByRole('link', { name: 'NCT02345678' }),
    ).toBeInTheDocument()
    // Status, phase and conditions still come from the result itself...
    expect(within(section).getByText('Recruiting')).toBeInTheDocument()
    expect(within(section).getByText('Phase 2')).toBeInTheDocument()
    expect(within(section).getByText('Breast cancer')).toBeInTheDocument()
    // ...everything brief-only reads as not reported.
    expect(
      within(section).getAllByText('Not reported').length,
    ).toBeGreaterThanOrEqual(10)
  })

  it('prints the safety, authority and informational lines verbatim', () => {
    const { container } = renderComparison([briefed])

    expect(screen.getByText(SAFETY)).toBeInTheDocument()
    expect(screen.getByText(AUTHORITY_SENTENCE)).toBeInTheDocument()
    expect(
      screen.getByText((text) => text.replace(/\s+/g, ' ').trim() === PRINT_LINE),
    ).toBeInTheDocument()
    const footer = container.querySelector('footer') as HTMLElement
    expect(footer.textContent).toContain(SAFETY)
    expect(footer.textContent).toContain(AUTHORITY_SENTENCE)
  })

  it('passes axe', async () => {
    const { container } = renderComparison()
    await expectNoA11yViolations(container)
  })
})
