import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { MatchResponse } from '../api'
import { SNAPSHOT_DATE } from '../lib/siteFacts'
import { expectNoA11yViolations } from '../test/a11y'
import { MATCH_WORDING, SAFETY, matchResponse } from '../test/helpers'
import { PrintableMatchSummary } from './PrintableMatchSummary'

/** Criterion text well past the screen card's 140-character truncation. */
const LONG_TEXT =
  'Histologically confirmed breast cancer with measurable disease according to RECIST 1.1 criteria and adequate organ function at screening, including hepatic, renal and cardiac function within protocol-defined limits for enrolment'

const AUTHORITY_SENTENCE =
  'The official registry entry and the trial contact are the authority for any trial.'

const PRINT_LINE =
  'Informational only — not medical advice. Confirm with the study team or the official registry entry before enrolling.'

/** Fixture with a violated criterion listed first and a long satisfied one,
 *  plus the fixture's unknown criterion, on the likely-eligible entry. */
function summaryResponse(): MatchResponse {
  const first = matchResponse.likely_eligible[0]
  return {
    ...matchResponse,
    likely_eligible: [
      {
        ...first,
        violated_count: 1,
        explanation: [
          {
            line: '#7 [Condition] Violated (confidence 0.95, profile field conditions): required condition "asthma" is absent',
            text: 'Diagnosis of asthma',
            kind: 'condition',
          },
          {
            line: '#1 [Age] Satisfied (confidence 0.90, profile field age): age 45 is within 18-75',
            text: LONG_TEXT,
            kind: 'condition',
          },
          ...first.explanation.slice(1),
        ],
      },
    ],
  }
}

function renderSummary(response: MatchResponse = summaryResponse()) {
  return render(
    <main>
      <h1>Match</h1>
      <PrintableMatchSummary response={response} />
    </main>,
  )
}

describe('PrintableMatchSummary', () => {
  it('renders the header, wording and snapshot source line', () => {
    const { container } = renderSummary()

    expect(
      screen.getByRole('heading', { name: 'TrialScope eligibility summary' }),
    ).toBeInTheDocument()
    expect(screen.getByText(MATCH_WORDING)).toBeInTheDocument()
    expect(screen.getByText(/Generated \d+ \w{3} \d{4}/)).toBeInTheDocument()
    expect(container.textContent).toContain(
      `Data from ClinicalTrials.gov · Registry snapshot ${SNAPSHOT_DATE}`,
    )
    // Plain headings only: no ids to collide with the screen cards.
    expect(container.querySelectorAll('[id]')).toHaveLength(0)
    expect(screen.queryAllByRole('button')).toHaveLength(0)
  })

  it('renders every verdict group with title, NCT id, registry link and counts', () => {
    renderSummary()

    expect(
      screen.getByRole('heading', { name: 'Likely eligible' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: 'Possibly eligible' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: 'Likely ineligible' }),
    ).toBeInTheDocument()

    const link = screen.getByRole('link', { name: 'NCT01000001' })
    expect(link).toHaveAttribute(
      'href',
      'https://clinicaltrials.gov/study/NCT01000001',
    )
    expect(
      screen.getByRole('heading', {
        name: 'A study of example therapy for breast cancer',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Satisfied 1 · Violated 1 · Unknown 1'),
    ).toBeInTheDocument()
    // Every fixture entry carries the same brief last-update date.
    expect(screen.getAllByText(/Last updated 1 Nov 2026/)).toHaveLength(3)
  })

  it('prints the full criterion text and orders satisfied, violated, then unknown', () => {
    renderSummary()

    // Full text, not the card's truncated form. Scoped to the first entry:
    // the ineligible fixture entry carries the same asthma text.
    expect(LONG_TEXT.length).toBeGreaterThan(140)
    const firstEntryHeading = screen.getByRole('heading', {
      name: 'A study of example therapy for breast cancer',
    })
    const firstEntry = firstEntryHeading.closest('section') as HTMLElement
    const longEl = within(firstEntry).getByText(LONG_TEXT)
    const violatedEl = within(firstEntry).getByText('Diagnosis of asthma')
    // Satisfied prints before Violated even though the response listed the
    // violated criterion first.
    expect(
      longEl.compareDocumentPosition(violatedEl) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()

    const entryHeading = screen.getByRole('heading', {
      name: 'A study of example therapy for breast cancer',
    })
    const entrySection = entryHeading.closest('section') as HTMLElement
    const lists = within(entrySection).getAllByRole('list')
    expect(lists).toHaveLength(2)
    // The unknown criterion stays out of the decided list...
    expect(
      within(lists[0]).queryByText('Diagnosis of breast cancer'),
    ).not.toBeInTheDocument()
    expect(within(lists[0]).getByText('Satisfied')).toBeInTheDocument()
    expect(within(lists[0]).getByText('Violated')).toBeInTheDocument()

    // ...and lives in its own Unknown sub-group.
    const unknownHeading = within(entrySection).getByRole('heading', {
      name: 'Unknown criteria (1)',
    })
    const unknownSection = unknownHeading.closest(
      'section',
    ) as HTMLElement
    expect(
      within(unknownSection).getByText('Diagnosis of breast cancer'),
    ).toBeInTheDocument()
    expect(within(unknownSection).getByText('Unknown')).toBeInTheDocument()

    // Kind, result, confidence, profile field and reason all print.
    expect(within(lists[0]).getByText('confidence 0.90')).toBeInTheDocument()
    expect(within(lists[0]).getByText('field age')).toBeInTheDocument()
    expect(
      within(lists[0]).getByText(/age 45 is within 18-75/),
    ).toBeInTheDocument()
  })

  it('prints the safety statement, authority sentence and disclaimer', () => {
    renderSummary()

    expect(screen.getByText(SAFETY)).toBeInTheDocument()
    expect(screen.getByText(AUTHORITY_SENTENCE)).toBeInTheDocument()
    expect(screen.getByText(PRINT_LINE)).toBeInTheDocument()
  })

  it('passes axe', async () => {
    const { container } = renderSummary()
    await expectNoA11yViolations(container)
  })
})
