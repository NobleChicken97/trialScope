import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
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

const appCss = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), '../App.css'),
  'utf8',
)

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
      expect(diagram).toHaveAccessibleName(/Parsed eligibility criteria/i)
      // No <title>: browsers render it as a tooltip over the drawing.
      expect(diagram.querySelector('title')).toBeNull()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/2 criteria/i)
    }

    const wide = container.querySelector('.criteria--wide')!
    expect(wide).toHaveAccessibleName('Parsed eligibility criteria')
    expect(wide).toHaveTextContent('2 criteria')
    expect(wide).toHaveTextContent('1 INCLUSION · 1 EXCLUSION')
    expect(wide).toHaveTextContent('ONE ROW PER CRITERION')

    const narrow = container.querySelector('.criteria--narrow')!
    expect(narrow).toHaveAccessibleName(/compact/i)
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

  it('fills every stage box opaquely and paints connectors before the stages', () => {
    expect(appCss).toMatch(
      /\.elig-node rect,\s*\nrect\.elig-node\s*\{[^}]*fill:\s*var\(--color-schematic-surface\)/s,
    )
    const { container } = render(<CriteriaSchematic criteria={criteria} />)

    for (const diagram of container.querySelectorAll('svg.criteria-diagram')) {
      const descendants = Array.from(diagram.querySelectorAll('*'))
      const firstStage = descendants.findIndex((el) =>
        el.matches('g.criteria-stage'),
      )
      expect(firstStage).toBeGreaterThan(0)
      const connectors = descendants.filter((el) =>
        el.matches('g.schematic-line, path.schematic-tick'),
      )
      expect(connectors.length).toBeGreaterThan(0)
      for (const connector of connectors) {
        expect(descendants.indexOf(connector)).toBeLessThan(firstStage)
      }

      const rects = Array.from(
        diagram.querySelectorAll('.elig-node rect, rect.elig-node'),
      )
      expect(rects).toHaveLength(4)
      for (const rect of rects) {
        expect(
          rect.closest('.elig-node') !== null ||
            rect.classList.contains('elig-node'),
        ).toBe(true)
      }
    }
  })

  it('aligns stages and keeps every label inside its box', () => {
    const { container } = render(<CriteriaSchematic criteria={criteria} />)

    for (const [variant, diagram] of [
      ['wide', container.querySelector('.criteria--wide')!],
      ['narrow', container.querySelector('.criteria--narrow')!],
    ] as const) {
      const stages = Array.from(diagram.querySelectorAll('g.criteria-stage'))
      expect(stages).toHaveLength(4)
      const rects = stages.map(
        (stage) => stage.querySelector('.elig-node rect') as SVGRectElement,
      )
      const boxes = rects.map((rect) => ({
        x: Number(rect.getAttribute('x')),
        y: Number(rect.getAttribute('y')),
        width: Number(rect.getAttribute('width')),
        height: Number(rect.getAttribute('height')),
      }))
      if (variant === 'wide') {
        expect(new Set(boxes.map((box) => box.y)).size).toBe(1)
        expect(new Set(boxes.map((box) => box.height)).size).toBe(1)
      } else {
        expect(new Set(boxes.map((box) => box.x)).size).toBe(1)
        expect(new Set(boxes.map((box) => box.width)).size).toBe(1)
        expect(new Set(boxes.map((box) => box.height)).size).toBe(1)
      }

      stages.forEach((stage, index) => {
        const box = boxes[index]
        const right = box.x + box.width
        const bottom = box.y + box.height
        for (const text of Array.from(stage.querySelectorAll('text'))) {
          const content = (text.textContent ?? '').trim()
          const x = Number(text.getAttribute('x'))
          const y = Number(text.getAttribute('y'))
          const size = text.classList.contains('schematic-name') ? 15 : 10
          const estimate = size * 0.62 * content.length
          expect(x + estimate, `${variant}: ${content}`).toBeLessThanOrEqual(
            right - 10,
          )
          expect(y, `${variant}: ${content}`).toBeLessThanOrEqual(bottom - 8)
        }
      })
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
