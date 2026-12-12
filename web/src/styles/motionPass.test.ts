import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Contracts for the T9 interaction layer.
 *
 * jsdom cannot run an IntersectionObserver, so these read the shipped CSS:
 * every new animation must sit inside `prefers-reduced-motion: no-preference`,
 * animate only compositor-friendly properties, run once, and leave the
 * magenta discipline of the existing design pass untouched.
 */

const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')

const t9Start = appCss.indexOf('/* T9 interaction and motion layer')
const t9Css = t9Start === -1 ? '' : appCss.slice(t9Start)

/** Balanced-brace body of the media block starting at `start`. */
function bodyAt(css: string, start: number): string {
  const open = css.indexOf('{', start)
  expect(open, 'media block without a body').toBeGreaterThan(-1)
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

/** Every no-preference media body in the T9 layer, concatenated. */
function motionCss(): string {
  const needle = '@media (prefers-reduced-motion: no-preference)'
  const bodies: string[] = []
  let index = t9Css.indexOf(needle)
  while (index !== -1) {
    bodies.push(bodyAt(t9Css, index))
    index = t9Css.indexOf(needle, index + needle.length)
  }
  expect(bodies.length).toBeGreaterThan(0)
  return bodies.join('\n')
}

/** Declarations inside one `@keyframes` block. */
function keyframeProperties(css: string, name: string): string[] {
  const start = css.indexOf(`@keyframes ${name}`)
  expect(start, `missing @keyframes ${name}`).toBeGreaterThan(-1)
  const body = bodyAt(css, start)
  return [...body.matchAll(/([a-z-]+)\s*:/g)].map((match) => match[1])
}

describe('T9 motion contracts', () => {
  it('authors every new animation and transition for motion-allowed readers', () => {
    const motion = motionCss()

    for (const selector of [
      '.route-frame',
      '.nav-link::after',
      '.cta:hover .cta-arrow',
      '.result-card:hover',
      '.results[data-animate=\'true\'] .result-card',
      "[data-reveal='']",
      "[data-reveal='draw']",
      ".stat-band[data-reveal='rule']",
      'details > summary::after',
    ]) {
      expect(motion).toContain(selector)
    }

    // The base layer only sets the final state: no animation outside the
    // no-preference block, so reduced-motion readers see it immediately.
    const baseCss = t9Css.slice(0, t9Css.indexOf('@media (prefers-reduced-motion'))
    expect(baseCss).not.toMatch(/\banimation:/)
    expect(baseCss).not.toMatch(/\btransition:/)
  })

  it('runs once, never loops, and never animates a layout property', () => {
    const motion = motionCss()
    expect(appCss).not.toMatch(/infinite/)
    expect(motion).not.toMatch(/animation-iteration-count/)
    expect(motion).not.toMatch(
      /(?:^|[^-])\b(?:width|height|top|left|right|bottom|margin|padding|font-size)\s*:/m,
    )

    for (const name of [
      'route-enter',
      'result-enter',
      'rule-sweep',
      'schematic-draw',
      'schematic-label',
    ]) {
      const properties = keyframeProperties(t9Css, name)
      expect(properties.length).toBeGreaterThan(0)
      for (const property of properties) {
        expect(['opacity', 'transform', 'stroke-dashoffset']).toContain(property)
      }
    }
  })

  it('keeps the new layer out of the accent role', () => {
    // Magenta stays on the existing CTA, stat band, key numbers, markers and
    // focus; the motion selectors themselves never recolour text or ground.
    expect(motionCss()).not.toMatch(/--color-accent(?:-|\)|\s)/)
  })

  it('gates the reveal behind the JS-armed class, so nothing hides without JS', () => {
    expect(t9Css).toContain("html.reveal-ready [data-reveal='']")
    expect(t9Css).toContain("html.reveal-ready [data-reveal='draw']")
    expect(t9Css).not.toMatch(/(?<!reveal-ready )\[data-reveal=''\]:not/)
  })
})
