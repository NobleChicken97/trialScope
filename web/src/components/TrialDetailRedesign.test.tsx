import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { TrialRecord } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { SAFETY, jsonResponse, mockApi, trialResponse } from '../test/helpers'
import { TrialDetail } from './TrialDetail'

/** The specification column, named by its heading. */
function specColumn() {
  return screen.getByRole('region', { name: 'At a glance' })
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
    expect(spec.getByText('Interventional')).toBeInTheDocument()
    expect(spec.getByText('Enrollment')).toBeInTheDocument()
    expect(spec.getByText('120')).toBeInTheDocument()
    expect(spec.getByText('Start')).toBeInTheDocument()
    expect(spec.getByText('14 Dec 2018')).toBeInTheDocument()
    expect(spec.getByText('Completion')).toBeInTheDocument()
    expect(spec.getByText('31 Dec 2024')).toBeInTheDocument()
    expect(spec.getByText('Age')).toBeInTheDocument()
    expect(spec.getByText('18+')).toBeInTheDocument()
    expect(spec.getByText('Sex')).toBeInTheDocument()
    expect(spec.getByText('All sexes')).toBeInTheDocument()
    expect(spec.getByText('Healthy volunteers')).toBeInTheDocument()
    expect(spec.getByText('No')).toBeInTheDocument()
    expect(spec.getByText('Breast cancer')).toBeInTheDocument()
    expect(spec.getByText('Countries')).toBeInTheDocument()
    expect(spec.getByText('Belgium')).toBeInTheDocument()
    expect(spec.getByText('Last updated')).toBeInTheDocument()
    expect(spec.getByText('1 Oct 2026')).toBeInTheDocument()
    expect(spec.getByText('Registry snapshot')).toBeInTheDocument()
    expect(spec.getByText('1 Nov 2026')).toBeInTheDocument()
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
      'Start',
      'Completion',
      'Age',
      'Sex',
      'Healthy volunteers',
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
      expect(diagram).toHaveAccessibleName(/Parsed eligibility criteria/i)
      expect(diagram.querySelector('title')).toBeNull()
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
    await waitFor(() => expect(alert).toHaveFocus())
    expect(alert).toHaveTextContent('Record not found')
    expect(alert).toHaveTextContent('unknown trial: NCT99999999')
    expect(alert).toHaveTextContent('NCT99999999')
    expect(
      within(alert).getByRole('link', { name: 'Return to results' }),
    ).toHaveAttribute('href', '/')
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
    await waitFor(() => expect(alert).toHaveFocus())
    // A 5xx is not a reader-facing message: the server's phrasing ("index
    // unavailable") is replaced by one sentence that says what to do next.
    expect(alert).toHaveTextContent(/having trouble right now \(HTTP 503\)/i)
    expect(alert).not.toHaveTextContent('index unavailable')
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

describe('TrialDetail structured brief', () => {
  it('orders the sheet: glance, studied, eligibility, outcomes, where, summary, description, interventions, publications', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const titles = screen
      .getAllByRole('heading', { level: 3 })
      .map((heading) => heading.textContent)
    expect(titles).toEqual([
      'At a glance',
      'What is being studied',
      'Who can join',
      'What is measured',
      'Where and when',
      'Registry summary',
      'Full registry description',
      'Interventions and arms',
      'Publications linked to this trial',
    ])
    expect(
      screen.getByText(
        'A recruiting phase 2 interventional trial for Breast cancer. ' +
          '120 participants; ran Dec 2018 to Dec 2024; Belgium.',
      ),
    ).toBeInTheDocument()
  })

  it('summarizes who can join and keeps the parsed schematic', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const join = screen.getByRole('region', { name: 'Who can join' })
    expect(within(join).getByText('18+')).toBeInTheDocument()
    expect(within(join).getByText('All sexes')).toBeInTheDocument()
    expect(within(join).getByText('No')).toBeInTheDocument()
    expect(
      within(join).getByText('2 (2 inclusion, 0 exclusion)'),
    ).toBeInTheDocument()
    // The source text and the numbered parser reading both stay.
    expect(within(join).getByText(/Inclusion Criteria/)).toBeInTheDocument()
    expect(parsedList()).toBeInTheDocument()
  })

  it('lists primary and secondary outcomes with a long-description disclosure', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const measured = screen.getByRole('region', { name: 'What is measured' })
    expect(
      within(measured).getByRole('heading', { name: 'Primary outcomes (1)' }),
    ).toBeInTheDocument()
    expect(
      within(measured).getByRole('heading', { name: 'Secondary outcomes (1)' }),
    ).toBeInTheDocument()
    expect(within(measured).getByText('Overall survival')).toBeInTheDocument()
    expect(
      within(measured).getByText('From enrolment to 24 months'),
    ).toBeInTheDocument()
    const disclosure = measured.querySelector('details')
    expect(disclosure).not.toBeNull()
    expect(disclosure).not.toHaveAttribute('open')
    expect(
      within(measured).getByText(/proportion of participants alive/i),
    ).toBeInTheDocument()
  })

  it('states where and when, and keeps the full description in the DOM', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const where = screen.getByRole('region', { name: 'Where and when' })
    expect(within(where).getByText('Belgium')).toBeInTheDocument()
    expect(where).toHaveTextContent(
      'Started 14 Dec 2018 · Completed 31 Dec 2024 · Last updated 1 Oct 2026',
    )

    const description = screen.getByRole('region', {
      name: 'Full registry description',
    })
    const details = description.querySelector('details')
    expect(details).not.toBeNull()
    expect(details).not.toHaveAttribute('open')
    expect(
      within(description).getByText(/longer registry description/i),
    ).toBeInTheDocument()
  })

  it('lists intervention and arm definitions', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const section = screen.getByRole('region', {
      name: 'Interventions and arms',
    })
    expect(
      within(section).getByText('Example therapy'),
    ).toBeInTheDocument()
    expect(
      within(section).getByText('Example therapy arm'),
    ).toBeInTheDocument()
    expect(
      within(section).getByText('Participants receive the example therapy.'),
    ).toBeInTheDocument()
    expect(
      within(section).getByText('A test drug given once daily.'),
    ).toBeInTheDocument()
    expect(within(section).getByText('EXPERIMENTAL')).toBeInTheDocument()
    expect(within(section).getByText('DRUG')).toBeInTheDocument()
  })
})

describe('TrialDetail reference layer', () => {
  it('opens a cited panel from a dotted term and closes back to it', async () => {
    const user = userEvent.setup()
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    expect(
      screen.getByText(/hover or focus a term to open its cited definition/i),
    ).toBeInTheDocument()

    const term = within(parsedList()).getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(term).toHaveTextContent('cancer')
    expect(term).toHaveAttribute('aria-expanded', 'false')
    expect(term).not.toHaveAttribute('aria-controls')

    await user.click(term)

    const panel = screen.getByRole('region', {
      name: 'Reference definition',
    })
    expect(panel).toHaveAttribute('id', 'reference-panel')
    expect(
      within(panel).getByRole('heading', { name: 'Cancer' }),
    ).toHaveFocus()
    expect(
      within(panel).getByText(/abnormal cells divide without control/i),
    ).toBeInTheDocument()

    const source = within(panel).getByRole('link', {
      name: /NCI Dictionary of Cancer Terms/,
    })
    expect(source).toHaveAttribute('target', '_blank')
    expect(source).toHaveAttribute('rel', 'noreferrer noopener')
    expect(
      within(panel).getByRole('link', {
        name: 'Search trials for Cancer',
      }),
    ).toHaveAttribute('href', '/search#q=Cancer')
    expect(
      within(panel).getByText(
        'General reference, not medical advice. The study team decides how a criterion applies.',
      ),
    ).toBeInTheDocument()

    expect(term).toHaveAttribute('aria-expanded', 'true')
    expect(term).toHaveAttribute('aria-controls', 'reference-panel')

    await user.click(
      screen.getByRole('button', { name: 'Close reference' }),
    )
    expect(
      screen.queryByRole('region', { name: 'Reference definition' }),
    ).not.toBeInTheDocument()
    expect(term).toHaveFocus()
    expect(term).toHaveAttribute('aria-expanded', 'false')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('swaps to a related term and Escape closes the panel, not the sheet', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={onClose} />)
    await screen.findByText(/Inclusion Criteria/)

    const term = within(parsedList()).getByRole('button', {
      name: 'Open reference: Cancer',
    })
    await user.click(term)

    await user.click(
      screen.getByRole('button', { name: 'Chemotherapy' }),
    )
    expect(
      screen.getByRole('heading', { name: 'Chemotherapy' }),
    ).toHaveFocus()
    expect(
      screen.getByText(/Drugs used to kill cancer cells/i),
    ).toBeInTheDocument()
    expect(term).toHaveAttribute('aria-expanded', 'false')

    await user.keyboard('{Escape}')

    expect(
      screen.queryByRole('region', { name: 'Reference definition' }),
    ).not.toBeInTheDocument()
    expect(term).toHaveFocus()
    expect(onClose).not.toHaveBeenCalled()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('opens a reference term from the registry text itself', async () => {
    const user = userEvent.setup()
    mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const raw = container.querySelector('.eligibility-text')
    expect(raw).not.toBeNull()
    const term = within(raw as HTMLElement).getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(term).toHaveTextContent('cancer')
    expect(raw).toHaveTextContent(
      /Inclusion Criteria: adults\d* with breast cancer\d*/,
    )
    expect(term).toHaveAttribute('aria-expanded', 'false')

    await user.click(term)

    expect(
      screen.getByRole('heading', { name: 'Cancer' }),
    ).toBeInTheDocument()
    expect(term).toHaveAttribute('aria-expanded', 'true')
    expect(term).toHaveAttribute('aria-controls', 'reference-panel')

    // The registry characters survive; only the two-digit markers are extra.
    expect((raw!.textContent ?? '').replace(/0[12]/g, '')).toBe(
      'Inclusion Criteria: adults with breast cancer.',
    )
    expect(raw!.querySelector('button button')).toBeNull()
  })

  it('opens a term that sits in the unparsed registry text', async () => {
    const user = userEvent.setup()
    const text =
      'Inclusion Criteria: adults with breast cancer. Exclusion Criteria: prior chemotherapy.'
    const record: TrialRecord = {
      ...trialResponse,
      eligibility_text: text,
      eligible_criteria: [
        {
          id: 1,
          polarity: 'inclusion',
          kind: 'age',
          confidence: 0.9,
          text: 'adults',
          span: [
            text.indexOf('adults'),
            text.indexOf('adults') + 'adults'.length,
          ],
        },
        {
          id: 2,
          polarity: 'inclusion',
          kind: 'condition',
          confidence: 0.82,
          text: 'breast cancer',
          span: [
            text.indexOf('breast cancer'),
            text.indexOf('breast cancer') + 'breast cancer'.length,
          ],
        },
      ],
    }
    mockApi({ trial: record })
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Exclusion Criteria/)

    const raw = container.querySelector('.eligibility-text') as HTMLElement
    const term = within(raw).getByRole('button', {
      name: 'Open reference: Chemotherapy',
    })
    expect(raw.querySelector('button button')).toBeNull()

    await user.click(term)
    expect(
      screen.getByRole('heading', { name: 'Chemotherapy' }),
    ).toBeInTheDocument()
    expect(term).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('lists the key terms found in the parsed criteria', async () => {
    const user = userEvent.setup()
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const criteriaTerms = screen.getByRole('list', {
      name: 'Key terms in these criteria',
    })
    expect(criteriaTerms).toBeInTheDocument()
    const chip = within(criteriaTerms).getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(chip).toHaveTextContent('Cancer')

    await user.click(chip)
    expect(
      screen.getByRole('heading', { name: 'Cancer' }),
    ).toBeInTheDocument()
    expect(chip).toHaveAttribute('aria-expanded', 'true')

    await user.keyboard('{Escape}')
    expect(chip).toHaveFocus()
  })

  it('opens the same panel from a key-term chip', async () => {
    const user = userEvent.setup()
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const keyTerms = screen.getByRole('list', { name: 'Key terms' })
    const chip = within(keyTerms).getByRole('button', {
      name: 'Open reference: Cancer',
    })
    expect(chip).toHaveTextContent('Cancer')

    await user.click(chip)
    expect(
      screen.getByRole('heading', { name: 'Cancer' }),
    ).toBeInTheDocument()
    expect(chip).toHaveAttribute('aria-expanded', 'true')

    await user.keyboard('{Escape}')
    expect(chip).toHaveFocus()
  })

  it('shows the ClinicalTrials.gov rate-limit note beside the registry link', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    expect(
      screen.getByText(
        'If the registry shows a 403, wait a minute and retry; it rate-limits automated traffic. The NCT ID above is the reliable lookup.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'View on ClinicalTrials.gov' }),
    ).toBeInTheDocument()
  })
})

describe.each(['dark', 'light'] as const)(
  'trial sheet axe in the %s theme',
  (theme) => {
    it('passes axe with the specification, schematic, legend and open panel', async () => {
      const user = userEvent.setup()
      document.documentElement.dataset.theme = theme
      mockApi()
      const { container } = render(
        <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
      )
      await screen.findByText(/Inclusion Criteria/)

      await user.click(
        within(parsedList()).getByRole('button', {
          name: 'Open reference: Cancer',
        }),
      )
      expect(
        screen.getByRole('region', { name: 'Reference definition' }),
      ).toBeInTheDocument()

      expect(document.documentElement.dataset.theme).toBe(theme)
      await expectNoA11yViolations(container)
    })
  },
)
