import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { TrialRecord } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { jsonResponse, mockApi, trialResponse } from '../test/helpers'
import { TrialDetail } from './TrialDetail'

/** The parsed-criteria list, named by its heading. */
function parsedList() {
  return screen.getByRole('list', { name: /parsed criteria/i })
}

describe('TrialDetail', () => {
  it('loads the trial record and links to the registry', async () => {
    const fetchMock = mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )

    expect(screen.getByRole('dialog')).toHaveAttribute('aria-busy', 'true')

    expect(await screen.findByText(/Inclusion Criteria/)).toBeInTheDocument()
    expect(screen.getAllByText('Belgium').length).toBeGreaterThan(0)
    expect(screen.getAllByText('18+').length).toBeGreaterThan(0)
    expect(
      screen.getByRole('link', { name: 'View on ClinicalTrials.gov' }),
    ).toHaveAttribute('href', 'https://clinicaltrials.gov/study/NCT01234567')
    const fhirLink = screen.getByRole('link', {
      name: 'FHIR R4 ResearchStudy export',
    })
    expect(fhirLink.getAttribute('href')).toMatch(
      /\/api\/v1\/trial\/NCT01234567\/fhir$/,
    )
    expect(fhirLink).toHaveAttribute('target', '_blank')
    expect(fetchMock).toHaveBeenCalledTimes(1)

    await expectNoA11yViolations(container)
  })

  it('highlights each parsed criterion span with a numbered marker', async () => {
    mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const marks = Array.from(container.querySelectorAll('mark.criterion-mark'))
    expect(marks.map((mark) => mark.getAttribute('data-criterion'))).toEqual([
      '1',
      '2',
    ])
    expect(marks[0]).toHaveTextContent('adults')
    expect(marks[1]).toHaveTextContent('breast cancer')
    // The remainder of the registered text stays as plain text.
    expect(screen.getByText(/Inclusion Criteria/)).toHaveTextContent(
      /Inclusion Criteria:/,
    )
  })

  it('lists kind, polarity and confidence for each parsed criterion', async () => {
    mockApi()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const list = within(parsedList())
    expect(list.getByText('Age')).toBeInTheDocument()
    expect(list.getByText('Condition')).toBeInTheDocument()
    expect(list.getAllByText('Inclusion')).toHaveLength(2)
    expect(list.getByText('confidence 0.90')).toBeInTheDocument()
    expect(list.getByText('confidence 0.82')).toBeInTheDocument()
    expect(list.getByText('adults')).toBeInTheDocument()
    // The recognized term is now a reference button inside the same row;
    // its full sentence is still the row's text content.
    expect(
      list.getByRole('button', { name: 'Open reference: Cancer' }),
    ).toHaveTextContent('cancer')
    expect(list.getAllByRole('listitem')).toHaveLength(2)
  })

  it('marks exclusion criteria distinctly', async () => {
    const text = 'Inclusion Criteria: adults. Exclusion Criteria: pregnant women.'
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
          span: [text.indexOf('adults'), text.indexOf('adults') + 'adults'.length],
        },
        {
          id: 2,
          polarity: 'exclusion',
          kind: 'pregnancy',
          confidence: 0.77,
          text: 'pregnant women',
          span: [
            text.indexOf('pregnant women'),
            text.indexOf('pregnant women') + 'pregnant women'.length,
          ],
        },
      ],
    }
    mockApi({ trial: record })
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const list = within(parsedList())
    expect(list.getByText('Exclusion')).toBeInTheDocument()
    expect(list.getByText('confidence 0.77')).toBeInTheDocument()
  })

  it('shows a hint and no highlights when no criteria were parsed', async () => {
    mockApi({ trial: { ...trialResponse, eligible_criteria: [] } })
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    expect(
      screen.getByText('No criteria were parsed for this trial.'),
    ).toBeInTheDocument()
    expect(container.querySelectorAll('mark.criterion-mark')).toHaveLength(0)
    await expectNoA11yViolations(container)
  })

  it('closes on Escape and on the close button', async () => {
    mockApi()
    const onClose = vi.fn()
    const user = userEvent.setup()
    render(<TrialDetail nctId="NCT01234567" onClose={onClose} />)
    await screen.findByText(/Inclusion Criteria/)

    await user.keyboard('{Escape}')
    expect(onClose).toHaveBeenCalledTimes(1)

    onClose.mockClear()
    await user.click(screen.getByRole('button', { name: 'Close trial details' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('moves focus into the dialog and traps Tab', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    const close = screen.getByRole('button', { name: 'Close trial details' })
    const print = screen.getByRole('button', { name: 'Print' })
    const fhir = screen.getByRole('link', {
      name: 'FHIR R4 ResearchStudy export',
    })
    expect(close).toHaveFocus()

    // Print precedes Close in the title row, so Shift+Tab from Close steps
    // back to Print, and again wraps from the first focusable to the last
    // (the FHIR export link in the trial footer).
    await user.tab({ shift: true })
    expect(print).toHaveFocus()
    await user.tab({ shift: true })
    expect(fhir).toHaveFocus()

    // Tab from the last focusable wraps back to the first one (Print).
    await user.tab()
    expect(print).toHaveFocus()
  })

  it('links publications from the registry record to PubMed and Europe PMC', async () => {
    const fetchMock = mockApi()
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const section = screen.getByRole('region', {
      name: 'Publications linked to this trial',
    })
    expect(
      screen.getByRole('heading', {
        name: 'Publications linked to this trial',
      }),
    ).toHaveAttribute('id', 'trial-evidence-heading')
    expect(section).toHaveTextContent(
      "A linked publication is not a statement that it reports this trial's results.",
    )

    const resultLink = within(section).getByRole('link', {
      name: 'PMID 36778595',
    })
    expect(resultLink).toHaveAttribute(
      'href',
      'https://pubmed.ncbi.nlm.nih.gov/36778595/',
    )
    expect(resultLink).toHaveAttribute('target', '_blank')
    expect(resultLink).toHaveAttribute('rel', 'noreferrer noopener')
    expect(within(section).getByText('RESULT')).toBeInTheDocument()

    const untypedLink = within(section).getByRole('link', {
      name: 'PMID 12345678',
    })
    expect(untypedLink).toHaveAttribute(
      'href',
      'https://pubmed.ncbi.nlm.nih.gov/12345678/',
    )

    const europeLinks = within(section).getAllByRole('link', {
      name: 'Europe PMC',
    })
    expect(europeLinks).toHaveLength(2)
    expect(europeLinks[0]).toHaveAttribute(
      'href',
      'https://europepmc.org/article/MED/36778595',
    )
    expect(europeLinks[0]).toHaveAttribute('target', '_blank')
    expect(europeLinks[0]).toHaveAttribute('rel', 'noreferrer noopener')
    expect(europeLinks[1]).toHaveAttribute(
      'href',
      'https://europepmc.org/article/MED/12345678',
    )

    // The malformed PMID in the fixture is dropped, never turned into a link.
    expect(within(section).queryByText(/not-a-pmid/)).not.toBeInTheDocument()
    expect(within(section).queryByText('BACKGROUND')).not.toBeInTheDocument()
    expect(
      within(section).queryByRole('link', { name: /not-a-pmid/i }),
    ).not.toBeInTheDocument()

    expect(fetchMock).toHaveBeenCalledTimes(1)
    await expectNoA11yViolations(container)
  })

  it('offers publication searches when no publications are linked', async () => {
    mockApi({ trial: { ...trialResponse, references: [] } })
    const { container } = render(
      <TrialDetail nctId="NCT01234567" onClose={vi.fn()} />,
    )
    await screen.findByText(/Inclusion Criteria/)

    const section = screen.getByRole('region', {
      name: 'Publications linked to this trial',
    })
    expect(section).toHaveTextContent(
      'No publications are linked in the registry record.',
    )
    const pubmedSearch = within(section).getByRole('link', {
      name: 'Search PubMed for NCT01234567',
    })
    expect(pubmedSearch).toHaveAttribute(
      'href',
      'https://pubmed.ncbi.nlm.nih.gov/?term=NCT01234567',
    )
    expect(pubmedSearch).toHaveAttribute('target', '_blank')
    expect(pubmedSearch).toHaveAttribute('rel', 'noreferrer noopener')

    const europeSearch = within(section).getByRole('link', {
      name: 'Search Europe PMC for NCT01234567',
    })
    expect(europeSearch).toHaveAttribute(
      'href',
      'https://europepmc.org/search?query=NCT01234567',
    )
    expect(europeSearch).toHaveAttribute('target', '_blank')
    expect(europeSearch).toHaveAttribute('rel', 'noreferrer noopener')

    await expectNoA11yViolations(container)
  })

  it('offers publication searches when references are absent', async () => {
    mockApi({ trial: { ...trialResponse, references: undefined } })
    render(<TrialDetail nctId="NCT01234567" onClose={vi.fn()} />)
    await screen.findByText(/Inclusion Criteria/)

    expect(
      screen.getByText('No publications are linked in the registry record.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Search PubMed for NCT01234567' }),
    ).toHaveAttribute(
      'href',
      'https://pubmed.ncbi.nlm.nih.gov/?term=NCT01234567',
    )
  })

  it('shows an API error with a retry action', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: 'unknown trial: NCT99999999',
            safety: 'Informational and educational project.',
          },
          404,
        ),
      ),
    )

    render(<TrialDetail nctId="NCT99999999" onClose={vi.fn()} />)

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'unknown trial: NCT99999999',
    )
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})
