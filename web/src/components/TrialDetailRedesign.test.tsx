import { render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { TrialRecord } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { SAFETY, jsonResponse, mockApi, trialResponse } from '../test/helpers'
import { TrialDetail } from './TrialDetail'

/** The specification column, named by its heading. */
function specColumn() {
  return screen.getByRole('region', { name: 'Specification' })
}

/** The parsed-criteria list, named by its heading. */
function parsedList() {
  return screen.getByRole('list', { name: /parsed criteria/i })
}

afterEach(() => {
  delete document.documentElement.dataset.theme
})

describe('TrialDetail specification column', () => {
  it('renders one mono row per field the record carries', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const spec = within(specColumn())
    expect(spec.getByText('NCT ID')).toBeInTheDocument()
    expect(spec.getByText('NCT01234567')).toBeInTheDocument()
    expect(spec.getByText('Status')).toBeInTheDocument()
    expect(spec.getByText('Recruiting')).toBeInTheDocument()
    expect(spec.getByText('Phase')).toBeInTheDocument()
    expect(spec.getByText('Phase 2')).toBeInTheDocument()
    expect(spec.getByText('Study type')).toBeInTheDocument()
    expect(spec.getByText('INTERVENTIONAL')).toBeInTheDocument()
    expect(spec.getByText('Enrollment')).toBeInTheDocument()
    expect(spec.getByText('120')).toBeInTheDocument()
    expect(spec.getByText('Age')).toBeInTheDocument()
    expect(spec.getByText('18 years and older')).toBeInTheDocument()
    expect(spec.getByText('Sex')).toBeInTheDocument()
    expect(spec.getByText('All')).toBeInTheDocument()
    expect(spec.getByText('Conditions')).toBeInTheDocument()
    expect(spec.getByText('Breast cancer')).toBeInTheDocument()
    expect(spec.getByText('Countries')).toBeInTheDocument()
    expect(spec.getByText('Belgium')).toBeInTheDocument()
    expect(spec.getByText('Last updated')).toBeInTheDocument()
    expect(spec.getByText('2026-10-01')).toBeInTheDocument()
    expect(spec.getByText('Registry snapshot')).toBeInTheDocument()
    expect(spec.getByText('2026-11-01')).toBeInTheDocument()
  })

  it('omits every row the record does not carry', async () => {
    const minimal: TrialRecord = {
      nct_id: 'NCT00000001',
      brief_title: 'Minimal record',
      summary: 'Only the fields the API sent.',
    }
    mockApi({ trial: minimal })
    render(<TrialDetail nctId="NCT00000001" onClose={vi.fn()} />)
    await screen.findByRole('heading', { name: 'Minimal record' })

    const spec = within(specColumn())
    expect(spec.getByText('NCT ID')).toBeInTheDocument()
    for (const label of [
      'Status',
      'Phase',
      'Study type',
      'Enrollment',
      'Age',
      'Sex',
      'Conditions',
      'Countries',
      'Last updated',
      'Registry snapshot',
    ]) {
      expect(spec.queryByText(label)).not.toBeInTheDocument()
    }
    // The design brief names fields the endpoint does not return; they must
    // not appear as empty rows for a later reader to trust.
    expect(spec.queryByText(/sponsor/i)).not.toBeInTheDocument()
    expect(spec.queryByText(/start date/i)).not.toBeInTheDocument()
    expect(spec.queryByText(/completion/i)).not.toBeInTheDocument()
  })
})

describe('TrialDetail eligibility schematic', () => {
  it('opens with a parse drawing whose counts match the numbered list', async () => {
    mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const figure = container.querySelector('figure.criteria-figure')
    expect(figure).not.toBeNull()
    const diagrams = figure!.querySelectorAll('svg.criteria-diagram')
    expect(diagrams).toHaveLength(2)
    for (const diagram of diagrams) {
      expect(diagram).toHaveAttribute('role', 'img')
      expect(diagram.querySelector('title')?.textContent).toBeTruthy()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/2 criteria/i)
    }

    const wide = figure!.querySelector('.criteria--wide')!
    expect(wide).toHaveTextContent('2 criteria')
    expect(wide).toHaveTextContent('2 INCLUSION · 0 EXCLUSION')

    // The drawing introduces the source text, not the other way round.
    const source = container.querySelector('figure.criteria-source')
    expect(source).not.toBeNull()
    expect(
      figure!.compareDocumentPosition(source!) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
  })

  it('numbers each underlined span to the same row in the list', async () => {
    mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const marks = Array.from(container.querySelectorAll('mark.criterion-mark'))
    const indexes = Array.from(
      container.querySelectorAll('.parsed-item .parsed-index'),
    )
    expect(marks.map((mark) => mark.getAttribute('data-criterion'))).toEqual([
      '1',
      '2',
    ])
    expect(indexes.map((index) => index.textContent)).toEqual(['01', '02'])
    expect(marks[0].querySelector('.criterion-marker')).toHaveTextContent('01')
    expect(marks[1].querySelector('.criterion-marker')).toHaveTextContent('02')

    const items = within(parsedList()).getAllByRole('listitem')
    expect(items[0]).toHaveTextContent('adults')
    expect(items[1]).toHaveTextContent('breast cancer')
    expect(marks[0]).toHaveTextContent('adults')
    expect(marks[1]).toHaveTextContent('breast cancer')
  })

  it('renders the confidence as a mono chip on each row', async () => {
    mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const chips = Array.from(
      container.querySelectorAll('.parsed-list .confidence-chip'),
    )
    expect(chips.map((chip) => chip.textContent)).toEqual([
      'confidence 0.90',
      'confidence 0.82',
    ])
    const list = within(parsedList())
    expect(list.getAllByText('Inclusion')).toHaveLength(2)
  })

  it('keeps the unparsed registry text and explains the legend', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const source = screen.getByText(/Inclusion Criteria/)
    expect(source.tagName).toBe('PRE')
    expect(source.textContent).toContain(' with ')
    expect(source.querySelectorAll('mark.criterion-mark')).toHaveLength(2)
    const legend = screen.getByText('Legend').closest('.criteria-legend')
    expect(legend).not.toBeNull()
    expect(
      within(legend as HTMLElement).getByText('Numbered underline'),
    ).toBeInTheDocument()
    expect(
      within(legend as HTMLElement).getByText('Polarity'),
    ).toBeInTheDocument()
    expect(
      within(legend as HTMLElement).getByText('Confidence'),
    ).toBeInTheDocument()
  })
})

describe('TrialDetail states and footer', () => {
  it('renders a sheet-shaped skeleton while the record loads', async () => {
    let release: (value: Response) => void = () => {}
    const pending = new Promise<Response>((resolve) => {
      release = resolve
    })
    vi.stubGlobal('fetch', vi.fn(() => pending))

    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    expect(screen.getByRole('dialog')).toHaveAttribute('aria-busy', 'true')
    expect(screen.getByRole('status')).toHaveTextContent(
      'Loading trial NCT01234567',
    )
    const skeleton = container.querySelector('.trial-skeleton')
    expect(skeleton).toHaveAttribute('aria-hidden', 'true')
    expect(skeleton?.querySelectorAll('.trial-skeleton__row')).toHaveLength(6)
    expect(
      skeleton?.querySelectorAll('.trial-skeleton__body .skeleton-bar')
        .length,
    ).toBeGreaterThan(2)

    release(jsonResponse(trialResponse))
    expect(await screen.findByText(/Inclusion Criteria/)).toBeInTheDocument()
    expect(container.querySelector('.trial-skeleton')).toBeNull()
  })

  it('gives a missing record its own state with a way back', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          { error: 'unknown trial: NCT99999999', safety: SAFETY },
          404,
        ),
      ),
    )

    render(<TrialDetail nctId="NCT99999999" onClose={vi.fn()} />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Record not found')
    expect(alert).toHaveTextContent('unknown trial: NCT99999999')
    expect(alert).toHaveTextContent('NCT99999999')
    expect(
      within(alert).getByRole('link', { name: 'Return to results' }),
    ).toHaveAttribute('href', '#/search')
    expect(
      within(alert).getByRole('button', { name: 'Try again' }),
    ).toBeInTheDocument()
  })

  it('shows a plain error block for a non-404 failure', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse({ error: 'index unavailable', safety: SAFETY }, 503),
      ),
    )
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('index unavailable')
    expect(
      within(alert).getByRole('button', { name: 'Try again' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'Return to results' }),
    ).not.toBeInTheDocument()
  })

  it('keeps the official registry link and the safety note', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    expect(screen.getByText('Official registry entry')).toBeInTheDocument()
    const link = screen.getByRole('link', {
      name: 'View on ClinicalTrials.gov',
    })
    expect(link).toHaveAttribute(
      'href',
      'https://clinicaltrials.gov/study/NCT01234567',
    )
    expect(link).toHaveAttribute('rel', 'noreferrer noopener')
    expect(screen.getByText(/not a medical device/i)).toBeInTheDocument()
  })
})

describe.each(['dark', 'light'] as const)(
  'trial sheet axe in the %s theme',
  (theme) => {
    it('passes axe with the specification, schematic and legend', async () => {
      document.documentElement.dataset.theme = theme
      mockApi()
      const { container } = render(
        <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
      )
      await screen.findByText(/Inclusion Criteria/)

      expect(document.documentElement.dataset.theme).toBe(theme)
      await expectNoA11yViolations(container)
    })
  },
)
