import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { ArchitectureDiagram } from './ArchitectureDiagram'

describe('ArchitectureDiagram', () => {
  it('renders the pipeline as one accessible image', () => {
    const { container } = render(<ArchitectureDiagram />)
    const svg = container.querySelector('svg')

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

    expect(container.querySelectorAll('.arch-node')).toHaveLength(10)
    expect(container.querySelectorAll('.arch-arrow')).toHaveLength(8)
    const offline = container.querySelector('.arch-offline')
    expect(offline).not.toBeNull()
    expect(offline).toHaveTextContent('Offline evaluation loop')
    expect(offline).toHaveTextContent('not on the request path')
    expect(container.querySelector('svg')).toHaveTextContent('BEIR collections')
    expect(container.querySelector('svg')).toHaveTextContent('Lucene baseline')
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
