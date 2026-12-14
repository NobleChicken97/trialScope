import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Contracts for the accessibility pass that the browser harness cannot keep
 * honest on its own: real (composited) contrast roles, control boundaries,
 * placeholder text, the skip link, route-change focus, focus indicators,
 * reduced-motion gating and the 320px header.
 *
 * Vitest runs with `css: false`, so this suite reads the shipped CSS and TSX.
 * Ratios are WCAG 2.x relative luminance from the resolved hex values.
 */

const here = dirname(fileURLToPath(import.meta.url))
const tokensCss = readFileSync(join(here, 'tokens.css'), 'utf8')
const baseCss = readFileSync(join(here, 'base.css'), 'utf8')
const indexCss = readFileSync(join(here, '../index.css'), 'utf8')
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
const appTsx = readFileSync(join(here, '../App.tsx'), 'utf8')

const LIGHT_SELECTOR = ":root[data-theme='light']"
const AUTO_LIGHT_SELECTOR = ":root:not([data-theme='dark'])"

type Declarations = Map<string, string>

function matchingBrace(css: string, open: number): number {
  let depth = 0
  for (let i = open; i < css.length; i += 1) {
    if (css[i] === '{') depth += 1
    if (css[i] === '}') depth -= 1
    if (depth === 0) return i
  }
  throw new Error('Unbalanced braces')
}

function blocksFor(css: string, selector: string): string[] {
  const blocks: string[] = []
  let index = css.indexOf(selector)
  while (index !== -1) {
    const brace = css.indexOf('{', index + selector.length)
    const between = css.slice(index + selector.length, brace)
    if (brace !== -1 && /^\s*$/.test(between)) {
      blocks.push(css.slice(brace + 1, matchingBrace(css, brace)))
    }
    index = css.indexOf(selector, index + selector.length)
  }
  return blocks
}

function declarationsFor(css: string, selector: string): Declarations {
  const declarations: Declarations = new Map()
  for (const block of blocksFor(css, selector)) {
    for (const match of block.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
      declarations.set(match[1], match[2].trim())
    }
  }
  return declarations
}

function resolveToken(
  token: string,
  theme: Declarations,
  root: Declarations,
): string {
  const seen = new Set<string>()
  let value = theme.get(token) ?? root.get(token)
  if (value === undefined) throw new Error(`Token ${token} is not defined`)
  for (;;) {
    const reference = /var\(\s*(--[\w-]+)\s*(?:,\s*([^)]*))?\)/.exec(value)
    if (reference === null) break
    const [, name, fallback] = reference
    if (seen.has(name)) throw new Error(`Circular var() at ${name}`)
    seen.add(name)
    const next = theme.get(name) ?? root.get(name) ?? fallback?.trim()
    if (next === undefined) throw new Error(`${token} references ${name}`)
    value = value.replace(reference[0], next)
  }
  return value.trim()
}

function hexToRgb(value: string): [number, number, number] {
  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value)
  if (match === null) throw new Error(`Expected hex, got "${value}"`)
  const hex =
    match[1].length === 3
      ? match[1].split('').map((c) => c + c).join('')
      : match[1]
  return [
    Number.parseInt(hex.slice(0, 2), 16),
    Number.parseInt(hex.slice(2, 4), 16),
    Number.parseInt(hex.slice(4, 6), 16),
  ]
}

function luminance([red, green, blue]: [number, number, number]): number {
  const linear = [red, green, blue].map((channel) => {
    const value = channel / 255
    return value <= 0.04045
      ? value / 12.92
      : ((value + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

function ratio(foreground: string, background: string): number {
  const a = luminance(hexToRgb(foreground))
  const b = luminance(hexToRgb(background))
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

const root = declarationsFor(tokensCss, ':root')
const light = declarationsFor(tokensCss, LIGHT_SELECTOR)
const autoLight = declarationsFor(tokensCss, AUTO_LIGHT_SELECTOR)

/** The last declaration block for an exact selector, flattened. */

describe('contrast roles for real rendered pairs', () => {
  it('defines the control-boundary role in all three theme scopes', () => {
    for (const [name, theme] of [
      ['dark', root],
      ['light', light],
      ['auto light', autoLight],
    ] as const) {
      expect(theme.get('--color-control-border'), name).toBeDefined()
    }
    expect(light.get('--color-control-border')).toBe(
      autoLight.get('--color-control-border'),
    )
  })

  it('clears 3:1 for a control boundary on the page and on its surface', () => {
    const failures: string[] = []
    for (const [themeName, theme] of [
      ['dark', root],
      ['light', light],
    ] as const) {
      const border = resolveToken('--color-control-border', theme, root)
      for (const surfaceToken of ['--color-bg', '--color-surface', '--color-surface-2']) {
        const surface = resolveToken(surfaceToken, theme, root)
        const value = ratio(border, surface)
        if (value < 3) {
          failures.push(
            `${themeName} control border on ${surfaceToken}: ${value.toFixed(2)}:1`,
          )
        }
      }
    }
    expect(failures).toEqual([])
  })

  it('clears 3:1 for the focus ring against every ground it is drawn on', () => {
    const failures: string[] = []
    for (const [themeName, theme] of [
      ['dark', root],
      ['light', light],
    ] as const) {
      const focus = resolveToken('--color-focus', theme, root)
      for (const surfaceToken of ['--color-bg', '--color-surface', '--color-surface-2']) {
        const surface = resolveToken(surfaceToken, theme, root)
        const value = ratio(focus, surface)
        if (value < 3) {
          failures.push(`${themeName} focus on ${surfaceToken}: ${value.toFixed(2)}:1`)
        }
      }
    }
    expect(failures).toEqual([])
  })

  it('gives placeholder text an AA role instead of the UA grey', () => {
    expect(baseCss).toMatch(/::placeholder\s*\{[^}]*color:\s*var\(--color-text-subtle\)/s)
    expect(baseCss).toMatch(/::placeholder\s*\{[^}]*opacity:\s*1/s)
  })

  it('applies the control-boundary role to every form-control family', () => {
    const rule = appCss.slice(appCss.lastIndexOf('Interactive control boundaries'))
    expect(rule).toContain('border-color: var(--color-control-border)')
    for (const selector of [
      '.search-row input',
      '.filter select',
      '.match-row input',
      '.match-field textarea',
      '.theme-toggle',
      '.export-button',
      '.secondary-button',
    ]) {
      expect(rule).toContain(selector)
    }
  })
})

describe('focus and keyboard contracts', () => {
  it('ships a skip link that targets main', () => {
    expect(appTsx).toContain('className="skip-link"')
    expect(appTsx).toContain('href="#main"')
    expect(appTsx).toMatch(/<main id="main" tabIndex=\{-1\}>/)
  })

  it('reveals the skip link on focus and gives it a visible ring', () => {
    expect(indexCss).toMatch(
      /\.skip-link:focus\s*\{[^}]*left:\s*1rem;[^}]*top:\s*1rem;/s,
    )
    expect(indexCss).toMatch(
      /\.skip-link:focus\s*\{[^}]*border:\s*2px solid var\(--color-accent-text\)/s,
    )
  })

  it('moves focus to the new h1 on a client-side route change', () => {
    expect(appTsx).toMatch(/querySelector<HTMLElement>\('main h1'\)/)
    expect(appTsx).toMatch(/heading\.tabIndex = -1/)
    expect(appTsx).toMatch(/heading\.focus\(\{ preventScroll: true \}\)/)
    // A landmark fallback, so focus never falls to <body>.
    expect(appTsx).toMatch(/getElementById\('main'\)\?\.focus/)
  })

  it('keeps :focus-visible and never suppresses it globally', () => {
    expect(baseCss).toMatch(
      /:focus-visible\s*\{[^}]*outline:\s*var\(--focus-ring-width\) solid var\(--color-focus\)/s,
    )
    expect(baseCss).not.toMatch(/(?:^|[^-])outline:\s*(?:none|0)\b/m)
    // The only suppressed outline is the programmatic skip/route target.
    expect(indexCss.match(/outline:\s*none/g) ?? []).toHaveLength(1)
    expect(appCss).not.toMatch(/(?:^|[^-])outline:\s*(?:none|0)\b/m)
  })

  it('drops the ring only on the two programmatic skip/route targets', () => {
    expect(indexCss).toMatch(/main:focus,\s*\n\s*main h1\[tabindex='-1'\]:focus\s*\{[^}]*outline:\s*none/s)
  })

  it('hides a closed disclosure body even though its grid is authored', () => {
    expect(indexCss).toMatch(
      /\.advanced-options:not\(\[open\]\)\s*>\s*:not\(summary\)\s*\{[^}]*display:\s*none/s,
    )
  })
})

describe('motion and 320px contracts', () => {
  it('keeps the global reduced-motion off switch', () => {
    expect(baseCss).toMatch(
      /@media \(prefers-reduced-motion: reduce\)\s*\{[\s\S]*?animation:\s*none !important/s,
    )
    expect(baseCss).toMatch(/transition-duration:\s*0\.01ms !important/)
    expect(baseCss).toMatch(/scroll-behavior:\s*auto !important/)
  })

  it('does not author motion outside a no-preference gate', () => {
    // hero-rise is the only transition/animation family authored in index.css;
    // it appears once and only after the no-preference gate opens.
    const gate = indexCss.indexOf('@media (prefers-reduced-motion: no-preference)')
    const animation = indexCss.indexOf('animation: hero-rise')
    expect(gate).toBeGreaterThan(-1)
    expect(animation).toBeGreaterThan(gate)
    expect(indexCss.match(/animation:\s*hero-rise/g) ?? []).toHaveLength(1)
  })

  it('fits the header at 320px by retiring the duplicate CTA pill', () => {
    expect(indexCss).toMatch(
      /@media \(max-width: 374px\)\s*\{\s*\.cta-pill\s*\{\s*display:\s*none;/s,
    )
    expect(indexCss).toMatch(/\.site-header__inner\s*\{[^}]*grid-template-columns:\s*1fr auto/s)
  })

  it('never lets the shell shrink below the 320px canvas', () => {
    expect(baseCss).toMatch(/body\s*\{[^}]*min-width:\s*320px/s)
  })

  it('keeps the skip link and route h1 out of the tab order', () => {
    expect(appTsx).toMatch(/<main id="main" tabIndex=\{-1\}>/)
    expect(appTsx).not.toMatch(/<h1[^>]*tabIndex=\{0\}/)
    expect(appTsx).not.toMatch(/tabIndex=\{[1-9]/)
  })
})


