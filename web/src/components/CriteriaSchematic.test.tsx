import { render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import type { EligibleCriterion } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { CriteriaSchematic } from './CriteriaSchematic'

const criteria: EligibleCriterion[] = [
  {
    id: 1,
    polarity: 'inclusion',
    kind: 'age',
    confidence: 0.9,
    text: 'Adults aged 18 to 75 years',
    span: [0, 26],
  },
  {
    id: 2,
    polarity: 'exclusion',
    kind: 'condition',
    confidence: 0.82,
    text: 'Prior chemotherapy within 12 months',
    span: [27, 62],
  },
]

afterEach(() => {
  delete document.documentElement.dataset.theme
})

describe('CriteriaSchematic', () => {
  it('draws the parse path with counts copied from the criteria', () => {
    const { container } = render(<CriteriaSchematic criteria={criteria} />)

    const diagrams = container.querySelectorAll('svg.criteria-diagram')
    expect(diagrams).toHaveLength(2)

    for (const diagram of diagrams) {
      expect(diagram).toHaveAttribute('role', 'img')
      expect(diagram.querySelector('title')?.textContent).toBeTruthy()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/2 criteria/i)
    }

    const wide = container.querySelector('.criteria--wide')!
    expect(wide.querySelector('title')).toHaveTextContent(
      'Parsed eligibility criteria',
    )
    expect(wide).toHaveTextContent('2 criteria')
    expect(wide).toHaveTextContent('1 INCLUSION · 1 EXCLUSION')
    expect(wide).toHaveTextContent('ONE ROW PER CRITERION')

    const narrow = container.querySelector('.criteria--narrow')!
    expect(narrow.querySelector('title')).toHaveTextContent(/compact/i)
    expect(narrow).toHaveTextContent('2 criteria')
    expect(narrow).toHaveTextContent('1 INCLUSION · 1 EXCLUSION')
  })

  it('wraps each stage in one non-focusable hover group', () => {
    const { container } = render(<CriteriaSchematic criteria={criteria} />)

    for (const diagram of container.querySelectorAll('svg.criteria-diagram')) {
      const stages = Array.from(diagram.querySelectorAll('g.criteria-stage'))
      expect(stages).toHaveLength(4)
      for (const stage of stages) {
        const nodes = Array.from(stage.children).filter((child) =>
          child.classList.contains('elig-node'),
        )
        expect(nodes).toHaveLength(1)
        expect(nodes[0].querySelectorAll('rect')).toHaveLength(1)
        expect(stage.querySelector('.schematic-kicker')).not.toBeNull()
        expect(stage.querySelector('.schematic-name')).not.toBeNull()
        expect(stage).not.toHaveAttribute('tabindex')
        expect(stage).not.toHaveAttribute('role')
        expect(stage.querySelector('a, button')).toBeNull()
      }
    }
  })

  it('keeps a zero-criteria record truthful', () => {
    const { container } = render(<CriteriaSchematic criteria={[]} />)

    const wide = container.querySelector('.criteria--wide')!
    expect(wide).toHaveTextContent('0 criteria')
    expect(wide).toHaveTextContent('0 INCLUSION · 0 EXCLUSION')
  })

  it.each(['dark', 'light'] as const)(
    'passes axe in the %s theme',
    async (theme) => {
      document.documentElement.dataset.theme = theme
      const { container } = render(
        <main>
          <CriteriaSchematic criteria={criteria} />
        </main>,
      )
      await expectNoA11yViolations(container)
    },
  )
})
