import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet and document contracts for the responsive, motion and delivery
 * pass (design track T7).
 *
 * jsdom cannot compute layout, so these are read against the shipped source:
 * the breakpoint ladder for every page, the one-shot motion layer, the single
 * reduced-motion off switch, the 24px target-size rules that the browser audit
 * found missing, and the two font preloads in index.html.
 *
 * The numbers match the audited matrix in docs/logs/DESIGN.md.
 */
const here = dirname(fileURLToPath(import.meta.url))
const webRoot = join(here, '../..')
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
const baseCss = readFileSync(join(here, 'base.css'), 'utf8')
const html = readFileSync(join(webRoot, 'index.html'), 'utf8')

/** Balanced-brace body of the @media block starting at `start`. */
function bodyAt(css: string, start: number): string {
  const open = css.indexOf('{', start)
  expect(open, 'media block without a body').toBeGreaterThan(-1)
  let depth = 0
  for (let i = open; i < css.length; i += 1) {
    if (css[i] === '{') depth += 1
    if (css[i] === '}') {
      depth -= 1
      if (depth === 0) return css.slice(open + 1, i)
    }
  }
  throw new Error('unbalanced braces')
}

/** Every @media body for an exact query, concatenated in source order. */
function mediaBlock(css: string, query: string): string {
  const needle = `@media ${query}`
  const bodies: string[] = []
  let index = css.indexOf(needle)
  while (index !== -1) {
    bodies.push(bodyAt(css, index))
    index = css.indexOf(needle, index + needle.length)
  }
  expect(bodies.length, `missing @media ${query}`).toBeGreaterThan(0)
  return bodies.join('\n')
}

describe('responsive ladder: phone to wide desktop', () => {
  it('shows every filter control at 360px instead of a nested scroll row', () => {
    const phone = mediaBlock(indexCss, '(max-width: 560px)')
    expect(phone).toMatch(
      /\.filter-grid\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0, 1fr\)\)/s,
    )
    expect(phone).toMatch(/\.filter-grid\s*\{[^}]*overflow:\s*visible/s)
    expect(phone).toMatch(/\.filter-grid\s*\{[^}]*scroll-snap-type:\s*none/s)
    expect(phone).toMatch(/\.search-row\s*\{[^}]*flex-direction:\s*column/s)
  })

  it('drops the dialog to a full-height sheet below 560px', () => {
    const phone = mediaBlock(appCss, '(max-width: 560px)')
    expect(phone).toMatch(/\.modal\s*\{[^}]*min-height:\s*100dvh/s)
    expect(phone).toMatch(/\.modal\s*\{[^}]*border:\s*0/s)
    expect(phone).toMatch(/\.measured-table\s*\{[^}]*min-width:\s*38rem/s)
  })

  it('turns the extracted-fields editor into cards below 560px', () => {
    const phone = mediaBlock(appCss, '(max-width: 560px)')
    expect(phone).toMatch(/\.extracted-table thead\s*\{[^}]*display:\s*none/s)
    expect(phone).toMatch(
      /\.extracted-table tr\s*\{[^}]*grid-template-columns:\s*minmax\(0, 1fr\) auto auto/s,
    )
    expect(phone).toMatch(
      /\.extracted-table td:nth-of-type\(1\)\s*\{[^}]*grid-column:\s*1 \/ -1/s,
    )
    expect(phone).toMatch(
      /\.extracted-table td:nth-of-type\(3\)\s*\{[^}]*justify-self:\s*end/s,
    )
  })

  it('folds the stats strip to two columns on phones and three up to 1535px', () => {
    expect(appCss).toMatch(
      /\.stats-strip\s*\{[^}]*grid-template-columns:\s*repeat\(5,\s*minmax\(0, 1fr\)\)/s,
    )
    const middle = mediaBlock(appCss, '(max-width: 1535px)')
    expect(middle).toMatch(
      /\.stats-strip\s*\{[^}]*grid-template-columns:\s*repeat\(3,\s*minmax\(0, 1fr\)\)/s,
    )
    expect(middle).toMatch(
      /\.stats-strip__item:nth-child\(3n \+ 1\)\s*\{[^}]*border-left:\s*0/s,
    )
    const phone = mediaBlock(appCss, '(max-width: 639px)')
    expect(phone).toMatch(
      /\.stats-strip\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0, 1fr\)\)/s,
    )
    expect(phone).toMatch(
      /\.stats-strip__item:nth-child\(2n \+ 1\)\s*\{[^}]*padding-left:\s*0/s,
    )
  })

  it('opens the tablet layout at 768px and the desktop layout at 1024px', () => {
    const tablet = mediaBlock(indexCss, '(min-width: 768px)')
    expect(tablet).toMatch(
      /\.results-header\s*\{[^}]*grid-template-columns:\s*minmax\(0, 1fr\) auto/s,
    )
    const desktop = mediaBlock(indexCss, '(min-width: 1024px)')
    expect(desktop).toMatch(
      /\.site-header__inner\s*\{[^}]*grid-template-areas:\s*'brand nav actions'/s,
    )
    expect(desktop).toMatch(
      /\.search-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 17rem\) minmax\(0, 1fr\)/s,
    )
    expect(desktop).toMatch(/\.filter-rail\s*\{[^}]*position:\s*sticky/s)
    expect(appCss).toMatch(
      /@media \(min-width: 1024px\)[\s\S]*?\.trial-sheet__body\s*\{[^}]*grid-template-columns:\s*minmax\(0, 19rem\) minmax\(0, 1fr\)/,
    )
    expect(appCss).toMatch(
      /@media \(min-width: 1024px\)[\s\S]*?\.match-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0, 27rem\) minmax\(0, 1fr\)/,
    )
  })

  it('keeps the about long-read single-column below 840px', () => {
    expect(appCss).toMatch(
      /@media \(max-width: 840px\)[\s\S]*?\.about-section\s*\{[^}]*grid-template-columns:\s*1fr/s,
    )
    expect(appCss).toMatch(
      /@media \(max-width: 720px\)[\s\S]*?\.loss-grid\s*\{[^}]*grid-template-columns:\s*1fr/s,
    )
  })

  it('widens the sheet at 1536 and 1920 without touching the dialog measure', () => {
    const wide = mediaBlock(indexCss, '(min-width: 1536px)')
    expect(wide).toMatch(/\.container\s*\{[^}]*max-width:\s*78rem/s)
    const ultra = mediaBlock(indexCss, '(min-width: 1920px)')
    expect(ultra).toMatch(/\.container\s*\{[^}]*max-width:\s*84rem/s)
    // The dialog keeps reading width: it is still clamped to --layout-max.
    expect(appCss).toMatch(
      /\.modal\s*\{[^}]*width:\s*min\(var\(--layout-max\),\s*100%\)/s,
    )
  })

  it('keeps the page free of horizontal scroll and shrinkable grid items', () => {
    expect(baseCss).toMatch(/body\s*\{[^}]*overflow-x:\s*clip/s)
    expect(baseCss).toMatch(/body\s*\{[^}]*min-width:\s*320px/s)
    // The match form is a grid item: without min-width: 0 the extracted table
    // pushed it 29px past the 360px sheet.
    expect(appCss).toMatch(/\.match-form\s*\{[^}]*min-width:\s*0/s)
    expect(appCss).toMatch(/\.extracted-panel\s*\{[^}]*min-width:\s*0/s)
    // Long tables scroll inside a labelled, focusable region instead of the page.
    expect(appCss).toMatch(
      /\.measured-table-wrap\s*\{[^}]*overflow-x:\s*auto/s,
    )
  })

  it('gives every text action a 24px target without adding a fill', () => {
    expect(appCss).toMatch(
      /\.result-actions button\s*\{[^}]*min-height:\s*1\.5rem/s,
    )
    expect(appCss).toMatch(
      /\.row-remove,\s*\n\.criteria-toggle\s*\{[^}]*min-height:\s*1\.5rem/s,
    )
    expect(indexCss).toMatch(/\.nav-link\s*\{[^}]*min-height:\s*1\.5rem/s)
    expect(indexCss).toMatch(/\.wordmark\s*\{[^}]*min-height:\s*1\.5rem/s)
    expect(indexCss).toMatch(/\.cta-secondary\s*\{[^}]*min-height:\s*1\.5rem/s)
    expect(appCss).toMatch(
      /\.entry-chip__remove\s*\{[^}]*width:\s*1\.5rem/s,
    )
    expect(appCss).toMatch(
      /\.trial-registry__link\s*\{[^}]*min-height:\s*1\.5rem/s,
    )
  })
})

describe('motion layer', () => {
  /** Every animation name the motion layer declares. */
  const animationNames = [
    ...indexCss.matchAll(/@keyframes\s+([\w-]+)/g),
    ...appCss.matchAll(/@keyframes\s+([\w-]+)/g),
  ].map((match) => match[1])

  it('declares only the motivated, one-shot animations', () => {
    expect(animationNames.sort()).toEqual([
      'hero-rise',
      'result-enter',
      'route-enter',
      'rule-sweep',
      'schematic-draw',
      'schematic-label',
      'scrim-in',
      'sheet-in',
      'skeleton-in',
    ])
  })

  it('never ships an infinite animation', () => {
    expect(indexCss).not.toMatch(/infinite/)
    expect(appCss).not.toMatch(/infinite/)
  })

  it('authors the hero entrance only for readers who allow motion', () => {
    const noPreference = mediaBlock(indexCss, '(prefers-reduced-motion: no-preference)')
    expect(noPreference).toMatch(
      /\.hero__eyebrow,\s*\n\s*\.hero__title,\s*\n\s*\.hero__lede,\s*\n\s*\.hero__actions\s*\{[^}]*animation:\s*hero-rise/s,
    )
    expect(noPreference).toMatch(/@keyframes hero-rise\s*\{[\s\S]*?translateY\(0\.5rem\)/)
    // Transform and opacity only: no layout property animates, so CLS stays 0.
    expect(noPreference).not.toMatch(/height:|width:|margin:/)
  })

  it('animates the dialog as a layer change, also gated', () => {
    const noPreference = mediaBlock(appCss, '(prefers-reduced-motion: no-preference)')
    expect(noPreference).toMatch(
      /\.modal-backdrop\s*\{[^}]*animation:\s*scrim-in/s,
    )
    expect(noPreference).toMatch(/\.modal\s*\{[^}]*animation:\s*sheet-in/s)
    expect(noPreference).toMatch(/@keyframes sheet-in\s*\{[\s\S]*?translateY\(0\.5rem\)/)
  })

  it('switches all of it off under prefers-reduced-motion: reduce', () => {
    const reduce = mediaBlock(baseCss, '(prefers-reduced-motion: reduce)')
    expect(reduce).toMatch(/animation:\s*none !important/s)
    expect(reduce).toMatch(/animation-delay:\s*0ms !important/s)
    expect(reduce).toMatch(/transition-duration:\s*0\.01ms !important/s)
    expect(reduce).toMatch(/scroll-behavior:\s*auto !important/s)
  })

  it('pins the dialog at full opacity when printing', () => {
    const print = mediaBlock(appCss, 'print')
    expect(print).toMatch(
      /\.modal,\s*\n\s*\.modal-backdrop\s*\{[^}]*animation:\s*none !important/s,
    )
    expect(print).toMatch(/opacity:\s*1 !important/s)
    expect(print).toMatch(/transform:\s*none !important/s)
  })

  it('gives hover and focus a transition on every interactive family', () => {
    expect(baseCss).toMatch(/button\s*\{[^}]*transition:/s)
    expect(baseCss).toMatch(/\na\s*\{[^}]*transition:/s)
    expect(indexCss).toMatch(/\.nav-link\s*\{[^}]*transition:/s)
    expect(indexCss).toMatch(/\.cta-pill\s*\{[^}]*transition:/s)
    expect(indexCss).toMatch(/\.cta-secondary\s*\{[^}]*transition:/s)
  })
})

describe('font delivery', () => {
  it('preloads the two variable fonts the first paint needs', () => {
    const preloads = [...html.matchAll(/<link\s+rel="preload"[\s\S]*?\/>/g)].map(
      (match) => match[0],
    )
    expect(preloads).toHaveLength(2)
    expect(preloads[0]).toMatch(/as="font"/)
    expect(preloads[0]).toMatch(/type="font\/woff2"/)
    expect(preloads[0]).toMatch(/crossorigin/)
    expect(preloads[0]).toMatch(
      /href="\/node_modules\/@fontsource-variable\/archivo\/files\/archivo-latin-wght-normal\.woff2"/,
    )
    expect(preloads[1]).toMatch(
      /href="\/node_modules\/@fontsource-variable\/jetbrains-mono\/files\/jetbrains-mono-latin-wght-normal\.woff2"/,
    )
  })

  it('does not inline font binaries into the blocking stylesheet', () => {
    const vite = readFileSync(join(webRoot, 'vite.config.ts'), 'utf8')
    expect(vite).toMatch(/assetsInlineLimit:\s*0/)
  })
})
