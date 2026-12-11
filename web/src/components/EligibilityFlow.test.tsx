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
