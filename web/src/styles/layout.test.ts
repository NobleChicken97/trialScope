import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contracts for the redesign.
 *
 * jsdom cannot compute layout, so a rendered page cannot prove "the header
 * is one row at 1024px" or "nothing overflows at 360px". These tests assert
 * the rules that make those statements true, so a regression in the
 * stylesheet fails the suite even though the geometry itself is verified by
 * review in a real browser. The DOM side (one nav, one CTA, four stats) is
 * covered in App.test.tsx and Hero.test.tsx.
 */

const here = dirname(fileURLToPath(import.meta.url))
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const baseCss = readFileSync(join(here, 'base.css'), 'utf8')

/** The stylesheet from the first desktop breakpoint onwards. */
const desktopCss = indexCss.slice(indexCss.indexOf('@media (min-width: 1024px)'))

describe('responsive layout contracts', () => {
  it('declares the 768px, 1024px and 1280px breakpoints over a 360px base', () => {
    // 360px is the base canvas: the mobile header, 2x2 stats and compact
    // schematic are the unqualified rules.
    expect(indexCss).toContain('360px is the base canvas')
    for (const width of [768, 1024, 1280]) {
      expect(indexCss).toContain(`@media (min-width: ${width}px)`)
    }
  })

  it('keeps the header on one row at 1024px and never wraps its items', () => {
    expect(indexCss).toMatch(
      /grid-template-areas:\s*'brand actions'\s*'nav nav'/,
    )
    expect(desktopCss).toMatch(
      /\.site-header__inner\s*\{[^}]*grid-template-areas:\s*'brand nav actions'/,
    )
    expect(desktopCss).toMatch(/\.site-nav\s*\{[^}]*justify-self:\s*center/)

    // No item may wrap inside itself: one row means one text line each.
    expect(indexCss).toMatch(/\.site-nav\s*\{[^}]*flex-wrap:\s*nowrap/s)
    expect(indexCss).toMatch(/\.nav-link\s*\{[^}]*white-space:\s*nowrap/s)
    expect(indexCss).toMatch(/\.cta-pill\s*\{[^}]*white-space:\s*nowrap/s)
    expect(indexCss).toMatch(/\.wordmark\s*\{[^}]*white-space:\s*nowrap/s)
  })

  it('cannot overflow horizontally at 360px', () => {
    // The full-bleed band is a normal block inside full-width main; the
    // container pads itself, so no 100vw breakout maths is needed (100vw
    // includes the scrollbar and would overflow).
    expect(baseCss).toMatch(/body\s*\{[^}]*overflow-x:\s*clip/s)
    expect(indexCss).not.toMatch(/100vw/)
    expect(indexCss).toMatch(
      /\.container\s*\{[^}]*padding-inline:\s*var\(--layout-gutter\)/s,
    )
    // The headline starts at 2.25rem: line one ("Search 9,000 trials.")
    // fits 360px minus the gutters at that size.
    expect(indexCss).toMatch(
      /\.hero__title\s*\{[^}]*font-size:\s*clamp\(2\.25rem,/s,
    )
  })

  it('wraps the stat band to 2x2 on phones and one row at 1024px', () => {
    expect(indexCss).toMatch(
      /\.stat-band \.stat-strip\s*\{[^}]*grid-template-columns:\s*repeat\(2, minmax\(0, 1fr\)\)/s,
    )
    expect(desktopCss).toMatch(
      /\.stat-band \.stat-strip\s*\{[^}]*grid-template-columns:\s*repeat\(4, minmax\(0, 1fr\)\)/s,
    )
  })

  it('prints the stat band with the contrast-gated accent pair', () => {
    // tokens.test.ts gates --color-on-accent on --color-accent at AA (4.5:1)
    // in both themes; the band must use that pair, not a hand-picked colour.
    expect(indexCss).toMatch(
      /\.stat-band\s*\{[^}]*background:\s*var\(--color-accent\)[^}]*color:\s*var\(--color-on-accent\)/s,
    )
  })

  it('uses the compact schematic below 1280px and the elevation at 1280px', () => {
    expect(indexCss).toMatch(/\.pipeline--wide\s*\{\s*display:\s*none/)
    expect(indexCss).toMatch(
      /\.pipeline--narrow\s*\{\s*width:\s*min\(100%, 26rem\)/,
    )
    const wideCss = indexCss.slice(
      indexCss.indexOf('@media (min-width: 1280px)'),
    )
    expect(wideCss).toMatch(/\.pipeline--wide\s*\{\s*display:\s*block/)
    expect(wideCss).toMatch(/\.pipeline--narrow\s*\{\s*display:\s*none/)
  })

  it('hides the schematic fine print below 1280px', () => {
    expect(indexCss).toMatch(/\.pipeline-fine\s*\{\s*display:\s*none/)
    const wideCss = indexCss.slice(
      indexCss.indexOf('@media (min-width: 1280px)'),
    )
    expect(wideCss).toMatch(/\.pipeline-fine\s*\{\s*display:\s*block/)
  })

  it('fills the first viewport with min-height and dvh, never a fixed height', () => {
    expect(indexCss).toMatch(
      /\.hero\s*\{[^}]*min-height:\s*calc\(100dvh - [\d.]+rem\)/s,
    )
    expect(indexCss).not.toMatch(/\bheight:\s*100vh/)
    expect(indexCss).toMatch(/\.hero__line\s*\{\s*display:\s*block/)
  })
})
