import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contracts for the match page redesign (design track T5).
 *
 * jsdom cannot compute layout, so the responsive and editorial rules are
 * asserted against the shipped stylesheet, the same way searchLayout.test.ts
 * covers T3: the profile and verdict columns stack below 1024px and split
 * above it, the form is a hairline spec sheet, and verdict rows are ruled
 * rather than boxed.
 */
const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
/** The stylesheet from the first desktop breakpoint onwards. */
const desktopCss = appCss.slice(appCss.indexOf('@media (min-width: 1024px)'))

describe('match page layout contracts', () => {
  it('stacks the profile and results below 1024px and splits them above it', () => {
    expect(appCss).toMatch(
      /\.match-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 1fr\)/s,
    )
    expect(desktopCss).toMatch(
      /\.match-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 27rem\) minmax\(0, 1fr\)/s,
    )
  })

  it('sets the profile form as hairline spec rows with mono labels', () => {
    expect(appCss).toMatch(
      /\.match-fieldset\s*\{[^}]*border-top:\s*1px solid var\(--color-border-strong\)/s,
    )
    expect(appCss).toMatch(
      /\.match-row\s*\{[^}]*grid-template-columns:\s*minmax\(7rem, 10rem\) minmax\(0, 1fr\)/s,
    )
    expect(appCss).toMatch(
      /\.match-row > label\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
    expect(appCss).toMatch(
      /\.match-row > label\s*\{[^}]*text-transform:\s*uppercase/s,
    )
  })

  it('sets results and criteria as hairline rows, never as cards', () => {
    expect(appCss).toMatch(
      /\.match-card\s*\{[^}]*border-top:\s*var\(--border-hairline\)/s,
    )
    expect(appCss).toMatch(/\.match-card\s*\{[^}]*border-radius:\s*0/s)
    expect(appCss).toMatch(/\.match-card\s*\{[^}]*box-shadow:\s*none/s)
    expect(appCss).toMatch(
      /\.criterion-row\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
  })

  it('drives the warning from theme tokens instead of the old light-only red', () => {
    expect(appCss).not.toMatch(/#fdecec/i)
    expect(appCss).not.toMatch(/#5c1414/i)
    expect(appCss).toMatch(
      /\.content-warning\s*\{[^}]*border-left:\s*3px solid var\(--color-danger\)/s,
    )
  })

  it('gives the verdict count a display face and states status in text', () => {
    expect(appCss).toMatch(
      /\.verdict-panel__count\s*\{[^}]*font-family:\s*var\(--font-display\)/s,
    )
    expect(appCss).toMatch(
      /\.verdict-panel__flag\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.verdict-panel\s*\{[^}]*border-top:\s*1px solid var\(--color-border-strong\)/s,
    )
  })
})
