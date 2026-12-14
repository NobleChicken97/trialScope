import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { AboutPage } from './AboutPage'

const here = dirname(fileURLToPath(import.meta.url))
const summary = readFileSync(
  join(here, '../../../docs/benchmarks/summary.md'),
  'utf8',
)

/** Collapse source and DOM whitespace so strings compare as one line. */
function flat(text: string): string {
  return text.replace(/\s+/g, ' ').trim()
}

/**
 * Traceability contract for design track T6: every metric, figure and source
 * rendered in the measured-numbers table must appear verbatim in
 * docs/benchmarks/summary.md. Table strings in AboutPage.tsx are copied from
 * that file; this test is the check that they stay in sync. The loss section
 * is checked separately against the same file; its labelled pre-unification
 * note is the only page figure that comes from ours-vs-lucene.md instead.
 */
describe('About page redesign contracts', () => {
  it('copies every measured table cell from summary.md', () => {
    render(<AboutPage />)

    const table = screen.getByRole('table', {
      name: /measured benchmarks/i,
    })
    const cells = Array.from(
      table.querySelectorAll(
        'th[scope="row"], td.measured-table__value, td.measured-table__source',
      ),
    )

    expect(cells).toHaveLength(105)
    for (const cell of cells) {
      const text = flat(cell.textContent ?? '')
      expect(summary, `"${text}" is not in summary.md`).toContain(text)
    }
  })

  it('puts the plain-language block between the hero and section 01', () => {
    render(<AboutPage />)

    const hero = document.querySelector('.about-hero')
    const plain = document.querySelector('.about-plain')
    const sectionOne = document.getElementById('about-what')
    expect(hero).not.toBeNull()
    expect(plain).not.toBeNull()
    expect(sectionOne).not.toBeNull()
    expect(
      hero!.compareDocumentPosition(plain!) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(
      plain!.compareDocumentPosition(sectionOne!) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    expect(plain!.querySelector('h2')?.textContent).toBe('In plain language')
  })

  it('uses summary.md numbers in the where-it-loses argument', () => {
    render(<AboutPage />)

    const loss = screen.getByRole('region', { name: 'Where it loses' })
    const lossText = flat(loss.textContent ?? '')
    const summaryText = flat(summary)

    for (const figure of [
      '+0.0706',
      'p=0.0024',
      '0.0302',
      'p=0.0236',
      '-0.0122',
      'p=0.0103',
      'Holm 0.0515',
      '-0.0074',
      'p=0.338',
    ]) {
      expect(
        summaryText,
        `${figure} is not in summary.md`,
      ).toContain(figure)
      expect(lossText).toContain(figure)
    }
  })

  it('opens with a display statement and keeps the PRD copy', () => {
    render(<AboutPage />)

    expect(
      screen.getByRole('heading', { level: 1, name: /about trialscope/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/A search engine for clinical trials, measured in the open/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/independent personal project/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/not affiliated with any company or sponsor/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/not a medical device and not medical advice/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/never stored/i)).toBeInTheDocument()
  })

  it.each(['dark', 'light'] as const)(
    'passes axe in the %s theme',
    async (theme) => {
      const previous = document.documentElement.dataset.theme
      document.documentElement.dataset.theme = theme
      try {
        const { container } = render(
          <main>
            <AboutPage />
          </main>,
        )
        await expectNoA11yViolations(container)
      } finally {
        if (previous === undefined) {
          delete document.documentElement.dataset.theme
        } else {
          document.documentElement.dataset.theme = previous
        }
      }
    },
  )
})
