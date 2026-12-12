import { render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { EligibilityFlow } from './EligibilityFlow'

/**
 * The eligibility flow is a signature schematic: profile facts, criteria,
 * a three-valued check and the grouped verdict. These contracts protect the
 * words that carry the meaning (status is never colour-only) and the two
 * drawing variants.
 */

afterEach(() => {
  delete document.documentElement.dataset.theme
})

describe('EligibilityFlow', () => {
  it('renders two labelled drawings with the four stages and three results', () => {
    const { container } = render(
      <main>
        <EligibilityFlow />
      </main>,
    )

    const diagrams = container.querySelectorAll('svg.eligibility-diagram')
    expect(diagrams).toHaveLength(2)

    for (const diagram of diagrams) {
      expect(diagram).toHaveAttribute('role', 'img')
      expect(diagram.querySelector('title')?.textContent).toBeTruthy()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/unknown/i)
    }

    const wide = container.querySelector('.eligibility--wide')!
    expect(wide.querySelector('title')).toHaveTextContent(
      'TrialScope eligibility matching flow',
    )
    expect(wide).toHaveTextContent('PROFILE')
    expect(wide).toHaveTextContent('Criteria')
    expect(wide).toHaveTextContent('SATISFIED')
    expect(wide).toHaveTextContent('VIOLATED')
    expect(wide).toHaveTextContent('UNKNOWN')
    expect(wide).toHaveTextContent('LIKELY ELIGIBLE')
    expect(wide).toHaveTextContent('POSSIBLY ELIGIBLE')
    expect(wide).toHaveTextContent('LIKELY INELIGIBLE')

    const narrow = container.querySelector('.eligibility--narrow')!
    expect(narrow.querySelector('title')).toHaveTextContent(/compact/i)
    expect(narrow).toHaveTextContent('UNKNOWN NEVER EXCLUDES')
  })

  it('states each status in words as well as a glyph', () => {
    const { container } = render(<EligibilityFlow />)

    for (const label of ['SATISFIED', 'VIOLATED', 'UNKNOWN']) {
      const nodes = Array.from(container.querySelectorAll('.elig-row')).filter(
        (row) => row.textContent?.includes(label),
      )
      expect(nodes.length).toBeGreaterThan(0)
      for (const node of nodes) {
        expect(node.querySelector('.schematic-note--strong')).not.toBeNull()
        expect(node.querySelector('.schematic-glyph')).not.toBeNull()
      }
    }
  })

  it('keeps every wide verdict label inside the drawing at 1280', () => {
    const { container } = render(
      <main>
        <EligibilityFlow />
      </main>,
    )

    const wide = container.querySelector('.eligibility--wide')!
    const viewBox = (wide.getAttribute('viewBox') ?? '')
      .split(/\s+/)
      .map(Number)
    expect(viewBox).toEqual([0, 0, 600, 300])

    const box = wide.querySelector('.elig-node--accent rect')!
    const boxRight =
      Number(box.getAttribute('x')) + Number(box.getAttribute('width'))
    // The verdict column ends before the canvas edge, leaving a margin.
    expect(boxRight).toBeLessThanOrEqual(viewBox[2] - 10)

    const labels = [
      'LIKELY ELIGIBLE',
      'POSSIBLY ELIGIBLE',
      'LIKELY INELIGIBLE',
    ]
    for (const label of labels) {
      const text = Array.from(wide.querySelectorAll('text')).find(
        (node) => node.textContent === label,
      )
      expect(text, label).toBeDefined()
      const x = Number(text!.getAttribute('x'))
      // 0.625rem mono at the shared tracking: 6.9px per character. The
      // estimate is deliberately pessimistic; the browser audit measured
      // the real glyphs at 1280.
      const estimate = x + label.length * 6.9
      expect(estimate, label).toBeLessThanOrEqual(boxRight - 4)
    }
  })

  it.each(['dark', 'light'] as const)(
    'passes axe in the %s theme',
    async (theme) => {
      document.documentElement.dataset.theme = theme
      const { container } = render(
        <main>
          <EligibilityFlow />
        </main>,
      )
      await expectNoA11yViolations(container)
    },
  )
})
