import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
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

const appCss = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), '../App.css'),
  'utf8',
)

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
      expect(diagram).toHaveAccessibleName(
        /TrialScope eligibility matching flow/i,
      )
      // No <title>: browsers render it as a tooltip over the drawing.
      expect(diagram.querySelector('title')).toBeNull()
      expect(diagram.querySelector('desc')?.textContent).toMatch(/unknown/i)
    }

    const wide = container.querySelector('.eligibility--wide')!
    expect(wide).toHaveAccessibleName('TrialScope eligibility matching flow')
    expect(wide).toHaveTextContent('PROFILE')
    expect(wide).toHaveTextContent('Criteria')
    expect(wide).toHaveTextContent('SATISFIED')
    expect(wide).toHaveTextContent('VIOLATED')
    expect(wide).toHaveTextContent('UNKNOWN')
    expect(wide).toHaveTextContent('LIKELY ELIGIBLE')
    expect(wide).toHaveTextContent('POSSIBLY ELIGIBLE')
    expect(wide).toHaveTextContent('LIKELY INELIGIBLE')

    const narrow = container.querySelector('.eligibility--narrow')!
    expect(narrow).toHaveAccessibleName(/compact/i)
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

  it('fills every stage box opaquely and paints connectors before the stages', () => {
    expect(appCss).toMatch(
      /\.elig-node rect,\s*\nrect\.elig-node\s*\{[^}]*fill:\s*var\(--color-schematic-surface\)/s,
    )
    const { container } = render(<EligibilityFlow />)

    for (const diagram of container.querySelectorAll(
      'svg.eligibility-diagram',
    )) {
      const descendants = Array.from(diagram.querySelectorAll('*'))
      const firstStage = descendants.findIndex((el) =>
        el.matches('.elig-stage'),
      )
      expect(firstStage).toBeGreaterThan(0)
      const connectors = descendants.filter((el) =>
        el.matches('g.schematic-line, path.schematic-tick'),
      )
      expect(connectors.length).toBeGreaterThan(0)
      for (const connector of connectors) {
        expect(descendants.indexOf(connector)).toBeLessThan(firstStage)
      }
    }
  })

  it('aligns the four wide columns and the stacked narrow stages', () => {
    const { container } = render(<EligibilityFlow />)

    const boxes = (root: Element) =>
      Array.from(root.querySelectorAll('.elig-stage')).map((stage) => {
        const rect = stage.querySelector(
          '.elig-node rect, rect.elig-node',
        ) as SVGRectElement
        return {
          x: Number(rect.getAttribute('x')),
          y: Number(rect.getAttribute('y')),
          width: Number(rect.getAttribute('width')),
          height: Number(rect.getAttribute('height')),
        }
      })

    const wide = boxes(container.querySelector('.eligibility--wide')!)
    expect(wide).toHaveLength(4)
    expect(new Set(wide.map((box) => box.y)).size).toBe(1)
    expect(new Set(wide.map((box) => box.height)).size).toBe(1)
    // Same width for the three fact columns; the verdict gets 146 so its
    // longest label keeps 10 units of padding.
    expect(wide[0].width).toBe(130)
    expect(wide[1].width).toBe(130)
    expect(wide[2].width).toBe(130)
    expect(wide[3].width).toBe(146)

    const narrow = boxes(container.querySelector('.eligibility--narrow')!)
    expect(narrow).toHaveLength(6)
    expect(new Set(narrow.map((box) => box.x)).size).toBe(1)
    expect(new Set(narrow.map((box) => box.width)).size).toBe(1)
  })

  it('keeps every stage label inside its box with padding', () => {
    const { container } = render(<EligibilityFlow />)

    for (const [variant, diagram] of [
      ['wide', container.querySelector('.eligibility--wide')!],
      ['narrow', container.querySelector('.eligibility--narrow')!],
    ] as const) {
      for (const stage of Array.from(diagram.querySelectorAll('.elig-stage'))) {
        const rect = stage.querySelector(
          '.elig-node rect, rect.elig-node',
        ) as SVGRectElement
        const left = Number(rect.getAttribute('x'))
        const right = left + Number(rect.getAttribute('width'))
        const bottom = Number(rect.getAttribute('y')) + Number(rect.getAttribute('height'))
        for (const text of Array.from(stage.querySelectorAll('text'))) {
          const content = (text.textContent ?? '').trim()
          const x = Number(text.getAttribute('x'))
          const y = Number(text.getAttribute('y'))
          const size = text.classList.contains('schematic-name')
            ? 15
            : text.classList.contains('elig-glyph-text')
              ? 12
              : 10
          const width = size * 0.62 * content.length
          if (text.classList.contains('elig-glyph-text')) {
            expect(x - width / 2, `${variant}: ${content}`).toBeGreaterThanOrEqual(left)
            expect(x + width / 2, `${variant}: ${content}`).toBeLessThanOrEqual(right)
          } else {
            expect(x, `${variant}: ${content}`).toBeGreaterThanOrEqual(left)
            expect(
              x + width,
              `${variant}: ${content}`,
            ).toBeLessThanOrEqual(right - 10)
          }
          expect(y, `${variant}: ${content}`).toBeLessThanOrEqual(bottom - 8)
        }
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
