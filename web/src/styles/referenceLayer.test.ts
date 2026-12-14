import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Contracts for the T11 reference layer.
 *
 * jsdom cannot hover, so these read the shipped CSS instead: the stage zoom
 * must be authored only for motion-allowed readers, the inline term must stay
 * text (dotted underline, no fill), and the panel must be a fixed overlay
 * with a phone bottom sheet.
 */

const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')

const t11Start = appCss.indexOf('/* T11 reference layer')
const t11Css = t11Start === -1 ? '' : appCss.slice(t11Start)

/** Balanced-brace body of the block starting at `start`. */
function bodyAt(css: string, start: number): string {
  const open = css.indexOf('{', start)
  expect(open, 'block without a body').toBeGreaterThan(-1)
  let depth = 0
  for (let index = open; index < css.length; index += 1) {
    if (css[index] === '{') depth += 1
    if (css[index] === '}') {
      depth -= 1
      if (depth === 0) return css.slice(open + 1, index)
    }
  }
  throw new Error('unbalanced braces')
}

/** Every no-preference media body in the T11 layer, concatenated. */
function motionCss(): string {
  const needle = '@media (prefers-reduced-motion: no-preference)'
  const bodies: string[] = []
  let index = t11Css.indexOf(needle)
  while (index !== -1) {
    bodies.push(bodyAt(t11Css, index))
    index = t11Css.indexOf(needle, index + needle.length)
  }
  return bodies.join('\n')
}

describe('T11 reference layer contracts', () => {
  it('is present after the T9 motion layer', () => {
    expect(t11Start).toBeGreaterThan(-1)
    expect(t11Css).toContain('.reference-panel')
    expect(t11Css).toContain('.term-link')
  })

  it('keeps the inline term as text that underlines on hover, never a filled control', () => {
    const termLink = t11Css.slice(
      t11Css.indexOf('.term-link {'),
      t11Css.indexOf('.term-link--key'),
    )
    expect(termLink).toContain('display: inline')
    expect(termLink).toContain('background: none')
    // At rest the term carries no underline: every criterion line has several
    // terms, and underlining them all made the paragraph a wall of rules.
    expect(termLink).toContain('text-decoration-line: none')
    expect(termLink).not.toContain('text-decoration-style: dotted')
    expect(termLink).not.toContain('padding: 0.55rem')

    // Key terms are the exception: they keep the dotted underline at rest so
    // the words the criteria turn on stay visibly marked.
    const keyTerm = t11Css.slice(
      t11Css.indexOf('.term-link--key'),
      t11Css.indexOf('.term-link::after'),
    )
    expect(keyTerm).toContain('text-decoration-line: underline')
    expect(keyTerm).toContain('text-decoration-style: dotted')
    expect(keyTerm).toContain('text-decoration-color: var(--color-accent)')

    const hover = t11Css.slice(
      t11Css.indexOf('.term-link:hover'),
      t11Css.indexOf('.parsed-criteria__hint'),
    )
    expect(hover).toContain('color: var(--color-accent-text)')
    expect(hover).toContain('text-decoration-line: underline')
    expect(hover).toContain('text-decoration-style: dotted')
    expect(hover).toContain('text-decoration-color: var(--color-accent)')
    expect(hover).toContain('text-decoration-thickness: 2px')
  })

  it('gates the FIG. 03 stage zoom behind prefers-reduced-motion: no-preference', () => {
    const firstMotion = t11Css.indexOf('@media (prefers-reduced-motion')
    expect(firstMotion).toBeGreaterThan(-1)
    const base = t11Css.slice(0, firstMotion)

    expect(base).toContain('.criteria-stage {')
    expect(base).toContain('transform-box: fill-box')
    expect(base).toContain('transform-origin: center')
    // Nothing scales before the reader allows motion.
    expect(base).not.toMatch(/scale\(/)

    const motion = motionCss()
    expect(motion).toContain('.criteria--wide .criteria-stage:hover')
    expect(motion).toContain('.criteria--narrow .criteria-stage:hover')
    // Both drawings lift far enough to read: 1.35x. The viewBoxes carry
    // margins on every side (checked in CriteriaSchematic.test.tsx) so the
    // lifted edge stage is not clipped.
    expect(motion).toMatch(/transform:\s*scale\(1\.35\)/)
    expect(motion).not.toMatch(/scale\((?:1\.(?:0[0-9]|1[0-9]|2[0-9]|3[0-4])|[2-9])/)
    expect(motion).toMatch(/transition:\s*transform 180ms/)
    expect(motion).toMatch(/transition:\s*stroke 180ms/)
  })

  it('does not animate layout properties and never loops', () => {
    expect(t11Css).not.toMatch(/infinite/)
    expect(motionCss()).not.toMatch(
      /(?:^|[^-])\b(?:width|height|top|left|right|bottom|margin|padding|font-size)\s*:/m,
    )
  })

  it('places the panel fixed: bottom sheet on phones, right column above 768', () => {
    const panel = t11Css.slice(
      t11Css.indexOf('.reference-panel {'),
      t11Css.indexOf('@media (min-width: 768px)', t11Css.indexOf('.reference-panel {')),
    )
    expect(panel).toContain('position: fixed')
    expect(panel).toContain('bottom: 0')
    expect(panel).toContain('overflow-y: auto')
    expect(panel).toContain('max-height: min(72dvh, 30rem)')

    const desktop = t11Css.slice(t11Css.indexOf('@media (min-width: 768px)'))
    expect(desktop).toMatch(
      /\.reference-panel\s*\{[^}]*width:\s*22rem/s,
    )
    expect(desktop).toMatch(/\.reference-panel\s*\{[^}]*border:\s*var\(--border-hairline-strong\)/s)
  })

  it('leaves no transform on the dialog after its entrance, so the fixed panel escapes the scroll box', () => {
    // A retained identity transform (`both`) would make `.modal` the
    // containing block for the fixed panel and clip the phone bottom sheet
    // to the dialog's full height.
    expect(appCss).toMatch(
      /\.modal\s*\{[^}]*animation:\s*sheet-in[^}]*backwards/s,
    )
    expect(appCss).not.toMatch(
      /\.modal\s*\{[^}]*animation:\s*sheet-in[^}]*both/s,
    )
  })

  it('keeps the registry note small and out of the action line', () => {
    expect(t11Css).toMatch(
      /\.trial-registry__note\s*\{[^}]*font-size:\s*0\.75rem/s,
    )
    expect(t11Css).not.toMatch(/\.trial-registry__note\s*\{[^}]*border:/s)
  })
})
