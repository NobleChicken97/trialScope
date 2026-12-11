import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contracts for the industrial-editorial pass.
 *
 * jsdom cannot compute SVG geometry or inherited fills, so these tests read
 * the shipped CSS and assert the drawing grammar and the magenta discipline
 * at the source. The DOM side lives in the schematic component tests.
 */

const here = dirname(fileURLToPath(import.meta.url))
const tokensCss = readFileSync(join(here, 'tokens.css'), 'utf8')
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
const baseCss = readFileSync(join(here, 'base.css'), 'utf8')

const wideCss = indexCss.slice(
  indexCss.indexOf('@media (min-width: 1280px)'),
)
const appWideCss = appCss.slice(
  appCss.indexOf('@media (min-width: 1280px)'),
)

describe('technical drawing grammar', () => {
  it('defines one stroke, label and fine-print scale for every schematic', () => {
    for (const token of [
      '--schematic-stroke',
      '--schematic-stroke-accent',
      '--schematic-kicker-size',
      '--schematic-label-size',
      '--schematic-note-size',
      '--schematic-tracking',
      '--schematic-tracking-kicker',
    ]) {
      expect(tokensCss).toContain(`${token}:`)
    }
  })

  it('feeds the same tokens into the hero, match, detail and About drawings', () => {
    // Hero pipeline.
    expect(indexCss).toMatch(
      /\.pipeline-diagram \.pipeline-kicker\s*\{[^}]*font-size:\s*var\(--schematic-kicker-size\)/s,
    )
    expect(indexCss).toMatch(
      /\.pipeline-line\s*\{[^}]*stroke-width:\s*var\(--schematic-stroke\)/s,
    )
    // About architecture.
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-label\s*\{[^}]*font-size:\s*var\(--schematic-label-size\)/s,
    )
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-line\s*\{[^}]*stroke-width:\s*var\(--schematic-stroke\)/s,
    )
    // Match flow and trial criteria use the shared classes.
    expect(appCss).toMatch(
      /\.schematic-kicker\s*\{[^}]*font-size:\s*var\(--schematic-kicker-size\)/s,
    )
    expect(appCss).toMatch(
      /\.elig-node rect,\s*\nrect\.elig-node\s*\{[^}]*stroke-width:\s*var\(--schematic-stroke\)/s,
    )
    expect(appCss).toMatch(
      /\.eligibility-diagram text,\s*\n\.criteria-diagram text\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
  })

  it('keeps every metadata label uppercase', () => {
    expect(indexCss).toMatch(
      /\.pipeline-diagram \.pipeline-kicker\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(indexCss).toMatch(
      /\.pipeline-diagram \.pipeline-note\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.schematic-kicker\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.schematic-note\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-detail\s*\{[^}]*text-transform:\s*uppercase/s,
    )
  })

  it('swaps stacked drawings for elevations instead of shrinking labels', () => {
    // Hero: wide only at 1280 and up.
    expect(indexCss).toMatch(/\.pipeline--wide\s*\{\s*display:\s*none/)
    expect(wideCss).toMatch(/\.pipeline--wide\s*\{\s*display:\s*block/)
    expect(wideCss).toMatch(/\.pipeline--narrow\s*\{\s*display:\s*none/)
    // Match flow and About architecture: same breakpoint.
    expect(appCss).toMatch(/\.eligibility--wide\s*\{\s*display:\s*none/)
    expect(appWideCss).toMatch(/\.eligibility--wide\s*\{\s*display:\s*block/)
    expect(appCss).toMatch(/\.architecture--wide\s*\{\s*display:\s*none/)
    expect(appWideCss).toMatch(/\.architecture--wide\s*\{\s*display:\s*block/)
    // The detail drawing lives in a narrower sheet, so it swaps at 1024.
    expect(appCss).toMatch(/\.criteria--wide\s*\{\s*display:\s*none/)
    expect(appCss).toMatch(
      /@media \(min-width: 1024px\)\s*\{[^}]*\.criteria--wide\s*\{\s*display:\s*block/s,
    )
  })
})

describe('magenta discipline', () => {
  it('never sets body links in accent type', () => {
    expect(baseCss).toMatch(
      /a\s*\{[^}]*color:\s*var\(--color-text\)[^}]*text-decoration-color:\s*var\(--color-accent\)/s,
    )
    expect(baseCss).not.toMatch(/a\s*\{[^}]*color:\s*var\(--color-accent-text\)/s)
  })

  it('keeps page and section kickers in the muted ink ramp', () => {
    for (const selector of [
      '.match-head__kicker',
      '.about-hero__kicker',
      '.stats-panel__kicker',
    ]) {
      const escaped = selector.replace('.', '\\.')
      expect(appCss).toMatch(
        new RegExp(`${escaped}\\s*\\{[^}]*color:\\s*var\\(--color-text-subtle\\)`, 's'),
      )
    }
    expect(appCss).toMatch(
      /\.extracted-panel__head \.mono-label\s*\{[^}]*color:\s*var\(--color-text-subtle\)/s,
    )
    expect(appCss).toMatch(
      /\.link-button\s*\{[^}]*color:\s*var\(--color-text\)[^}]*text-decoration-color:\s*var\(--color-accent\)/s,
    )
    expect(appCss).toMatch(
      /\.match-hint--privacy \.mono-label\s*\{[^}]*color:\s*var\(--color-text-subtle\)/s,
    )
  })

  it('still spends the accent on the things that carry it', () => {
    expect(baseCss).toMatch(
      /:focus-visible\s*\{[^}]*outline:\s*var\(--focus-ring-width\) solid var\(--color-focus\)/s,
    )
    expect(indexCss).toMatch(
      /\.cta\s*\{[^}]*background:\s*var\(--color-accent\)/s,
    )
    expect(indexCss).toMatch(
      /\.stat-band\s*\{[^}]*background:\s*var\(--color-accent\)[^}]*color:\s*var\(--color-on-accent\)/s,
    )
    expect(indexCss).toMatch(
      /\.pipeline-check\s*\{[^}]*stroke:\s*var\(--color-accent\)/s,
    )
    expect(appCss).toMatch(
      /\.elig-marker\s*\{[^}]*fill:\s*var\(--color-accent\)/s,
    )
  })
})
