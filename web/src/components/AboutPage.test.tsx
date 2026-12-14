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
    expect(screen.getByText(/independent personal project/i)).toBeInTheDocument()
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

  it('opens with a plain-language what and why before the editorial sections', () => {
    render(<AboutPage />)

    const plain = screen.getByRole('region', { name: 'In plain language' })
    expect(plain).toHaveTextContent(
      /records are long and written in research language/i,
    )
    expect(plain).toHaveTextContent(
      /rearranges those public records into search results and a trial brief/i,
    )
    expect(plain).toHaveTextContent(
      /parses inclusion and exclusion rules/i,
    )
    expect(plain).toHaveTextContent(
      /does not decide whether you can join a trial, diagnose, treat or give medical advice/i,
    )

    expect(
      within(plain).getByRole('link', { name: 'Search' }),
    ).toHaveAttribute('href', '/')
    expect(
      within(plain).getByRole('link', { name: 'Match' }),
    ).toHaveAttribute('href', '/match')
    expect(
      within(plain).getByRole('link', { name: 'Glossary' }),
    ).toHaveAttribute('href', '/glossary')
    expect(
      within(plain).getByRole('link', { name: 'Info' }),
    ).toHaveAttribute('href', '/info')
    expect(plain).toHaveTextContent(/shows what is indexed/i)
    expect(plain).toHaveTextContent(/how fast it answers/i)

    const firstSection = screen.getByRole('region', { name: 'What it is' })
    expect(
      plain.compareDocumentPosition(firstSection) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
  })

  it('renders the seven editorial sections under mono labels', () => {
    render(<AboutPage />)

    for (const heading of [
      'What it is',
      'How it is measured',
      'Where it loses',
      'Safety',
      'Independence',
      'Data attribution',
      'Limitations',
    ]) {
      expect(
        screen.getByRole('heading', { name: heading }),
      ).toBeInTheDocument()
    }

    for (const label of [
      '01 / What it is',
      '02 / How it is measured',
      '03 / Where it loses',
      '04 / Safety',
      '05 / Independence',
      '06 / Data',
      '07 / Limits',
    ]) {
      expect(screen.getByText(label)).toBeInTheDocument()
    }
  })

  it('summarizes the limitations', () => {
    render(<AboutPage />)

    expect(screen.getByRole('heading', { name: 'Limitations' })).toBeInTheDocument()
    expect(screen.getByText(/never dropped/i)).toBeInTheDocument()
    expect(
      screen.getByText(/LLM-proxy labels, not adjudicated clinical ground truth/i),
    ).toBeInTheDocument()
  })

  it('shows the architecture diagram', () => {
    render(<AboutPage />)

    const diagrams = screen.getAllByRole('img', {
      name: /TrialScope architecture/i,
    })
    expect(diagrams).toHaveLength(2)
    expect(
      screen.getByRole('img', { name: /TrialScope architecture, compact/i }),
    ).toBeInTheDocument()
  })

  it('gives the loss section the same weight as the win', () => {
    render(<AboutPage />)

    const loss = screen.getByRole('region', { name: 'Where it loses' })
    expect(loss).toHaveTextContent(
      /beats Lucene at matched 1\.2\/0\.75 weighting/i,
    )
    expect(loss).toHaveTextContent('+0.0706')
    expect(loss).toHaveTextContent('p=0.0024')
    expect(loss).toHaveTextContent('0.0302 behind')
    expect(loss).toHaveTextContent('p=0.0236')
    expect(loss).toHaveTextContent('-0.0122')
    expect(loss).toHaveTextContent('p=0.0103')
    expect(loss).toHaveTextContent('Holm 0.0515')
    expect(loss).toHaveTextContent('-0.0074')
    expect(loss).toHaveTextContent('p=0.338')
    expect(loss).toHaveTextContent('0.0126')
    expect(loss).toHaveTextContent('p=0.0026')
  })

  it('lists the measured numbers in five row groups with mono sources', () => {
    render(<AboutPage />)

    const table = screen.getByRole('table', {
      name: /measured benchmarks/i,
    })

    const groups = table.querySelectorAll('tbody')
    expect(groups).toHaveLength(5)
    expect(
      Array.from(groups, (group) =>
        group.querySelector('th[scope="rowgroup"]')?.textContent,
      ),
    ).toEqual([
      'Retrieval',
      'Latency',
      'Memory and index',
      'Eligibility parser',
      'Tests at v1.1',
    ])

    // Header row + five group rows + 35 measured rows.
    expect(within(table).getAllByRole('row')).toHaveLength(41)
    expect(
      within(table).getByRole('rowheader', {
        name: 'nDCG@10, nfcorpus, ours (plain BM25, Porter)',
      }),
    ).toBeInTheDocument()
    expect(within(table).getByText('0.3096')).toBeInTheDocument()
    expect(within(table).getByText('0.3218')).toBeInTheDocument()
    expect(
      within(table).getByText('+0.0339 ± 0.0266 (t = 2.85)'),
    ).toBeInTheDocument()
    expect(within(table).getByText('102 MB')).toBeInTheDocument()
    expect(within(table).getByText('0.778')).toBeInTheDocument()
    expect(
      within(table).getByText('323 (plus the ignored 100k differential)'),
    ).toBeInTheDocument()
    expect(
      within(table).getAllByText('docs/benchmarks/ours-vs-lucene.md'),
    ).toHaveLength(4)
    expect(
      within(table).getAllByText('docs/logs/CP19-v2.md'),
    ).toHaveLength(3)
  })
})
