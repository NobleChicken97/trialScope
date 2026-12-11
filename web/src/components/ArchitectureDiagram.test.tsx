import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { ArchitectureDiagram } from './ArchitectureDiagram'

describe('ArchitectureDiagram', () => {
  it('renders the pipeline as one accessible image', () => {
    const { container } = render(<ArchitectureDiagram />)
    const svg = container.querySelector('.architecture--wide')

    expect(svg).not.toBeNull()
    expect(svg).toHaveAttribute('role', 'img')
    expect(svg).toHaveAccessibleName(/ClinicalTrials\.gov/)
    expect(svg!.querySelector('title')?.textContent).toBe(
      'TrialScope architecture',
    )
    const desc = svg!.querySelector('desc')?.textContent ?? ''
    expect(desc).toMatch(/ClinicalTrials\.gov/)
    expect(desc).toMatch(/offline/i)

    for (const rect of svg!.querySelectorAll('.arch-node > rect:first-child')) {
      expect(rect).toHaveAttribute('rx', '0')
    }

    for (const label of [
      'ClinicalTrials.gov',
      'Ingest',
      'Document store',
      'NLP / eligibility parser',
      'Index builder',
      'Query server',
      'Web UI',
    ]) {
      expect(svg).toHaveTextContent(label)
    }
    expect(svg).toHaveTextContent('BM25F')
    expect(svg).toHaveTextContent('WAND/BMW')
    expect(svg).toHaveTextContent('reranker')
  })

  it('draws the offline evaluation loop separately from the request path', () => {
    const { container } = render(<ArchitectureDiagram />)
    const wide = container.querySelector('.architecture--wide')!

    expect(wide.querySelectorAll('.arch-node')).toHaveLength(10)
    expect(wide.querySelectorAll('.arch-arrow')).toHaveLength(8)
    const offline = wide.querySelector('.arch-offline')
    expect(offline).not.toBeNull()
    expect(offline).toHaveTextContent('Offline evaluation loop')
    expect(offline).toHaveTextContent('not on the request path')
    expect(wide).toHaveTextContent('BEIR collections')
    expect(wide).toHaveTextContent('Lucene baseline')
  })

  it('offers a stacked compact drawing instead of shrinking the elevation', () => {
    const { container } = render(<ArchitectureDiagram />)
    const narrow = container.querySelector('.architecture--narrow')

    expect(narrow).not.toBeNull()
    expect(narrow).toHaveAttribute('role', 'img')
    expect(narrow!.querySelector('title')).toHaveTextContent(/compact/i)
    expect(narrow!.querySelectorAll('.arch-node')).toHaveLength(7)
    expect(narrow!.querySelectorAll('.arch-arrow')).toHaveLength(6)
    expect(narrow).toHaveTextContent('Query server')
    expect(narrow).toHaveTextContent('OFFLINE EVALUATION')
    expect(narrow).toHaveTextContent('NOT SERVING')
  })

  it('passes axe', async () => {
    const { container } = render(
      <main>
        <ArchitectureDiagram />
      </main>,
    )

    await expectNoA11yViolations(container)
  })
})
