import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
/**
 * Stylesheet contracts for the search page redesign (design track T3).
 *
 * jsdom cannot compute layout, so the responsive behaviour is asserted
 * against the shipped stylesheet, the same way styles/layout.test.ts covers
 * the T2 header and hero: the rail is a scroll-snap row below 1024px and a
 * sticky column beside the results above it, and the result entries are
 * hairline-separated rows rather than cards.
 */
const here = dirname(fileURLToPath(import.meta.url))
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
/** The stylesheet from the first desktop breakpoint onwards. */
const desktopCss = indexCss.slice(indexCss.indexOf('@media (min-width: 1024px)'))
describe('search page layout contracts', () => {
  it('stacks the rail and turns the controls into a scroll-snap row below 1024px', () => {
    expect(indexCss).toMatch(
      /\.search-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 1fr\)/s,
    )
    expect(indexCss).toMatch(
      /\.filter-grid\s*\{[^}]*scroll-snap-type:\s*x proximity/s,
    )
    expect(indexCss).toMatch(/\.filter\s*\{[^}]*scroll-snap-align:\s*start/s)
    expect(indexCss).toMatch(/\.filter\s*\{[^}]*flex:\s*0 0 11rem/s)
  })
  it('pins the rail beside the results at 1024px and stacks the controls', () => {
    expect(desktopCss).toMatch(
      /\.search-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 17rem\) minmax\(0, 1fr\)/s,
    )
    expect(desktopCss).toMatch(/\.filter-rail\s*\{[^}]*position:\s*sticky/s)
    expect(desktopCss).toMatch(
      /\.filter-grid\s*\{[^}]*scroll-snap-type:\s*none/s,
    )
  })
  it('sets results as hairline rows with a mono gutter, never as cards', () => {
    expect(appCss).toMatch(
      /\.result-card\s*\{[^}]*border-top:\s*var\(--border-hairline\)/s,
    )
    expect(appCss).toMatch(/\.result-card\s*\{[^}]*box-shadow:\s*none/s)
    expect(appCss).toMatch(/\.result-card\s*\{[^}]*border-radius:\s*0/s)
    // Titles wrap in full: clipping a study name is a content defect, not a
    // scannability feature.
    expect(appCss).not.toMatch(/\.result-title\s*\{[^}]*-webkit-line-clamp/s)
    expect(appCss).toMatch(/\.result-title\s*\{[^}]*overflow-wrap:\s*anywhere/s)
    expect(appCss).toMatch(
      /\.result-card\s*\{[^}]*grid-template-columns:\s*8\.5rem minmax\(0, 1fr\)/s,
    )
  })
  it('styles snippet highlights with the gated accent pair, not a hard-coded yellow', () => {
    expect(appCss).toMatch(
      /\.snippet mark\s*\{[^}]*background:\s*var\(--color-accent-soft\)/s,
    )
    expect(appCss).toMatch(
      /\.snippet mark\s*\{[^}]*border-bottom:\s*1px solid var\(--color-accent\)/s,
    )
    expect(appCss).not.toMatch(/#ffe58a/i)
  })
})
