import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Contract tests for the TrialScope token sheet.
 *
 * Vitest runs with `css: false`, so the browser never parses tokens.css in
 * this suite; reading the file directly lets us assert the shipped source.
 * The contrast maths is WCAG 2.x relative luminance, computed from the
 * resolved hex values rather than from a browser.
 */

const tokensCss = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), 'tokens.css'),
  'utf8',
)

const LIGHT_SELECTOR = ":root[data-theme='light']"
const AUTO_LIGHT_SELECTOR = ":root:not([data-theme='dark'])"

/** Every semantic colour role a component may use. */
const SEMANTIC_COLOR_TOKENS = [
  '--color-bg',
  '--color-surface',
  '--color-surface-2',
  '--color-surface-3',
  '--color-text',
  '--color-text-muted',
  '--color-text-subtle',
  '--color-text-inverse',
  '--color-border',
  '--color-border-strong',
  '--color-control-border',
  '--color-accent',
  '--color-accent-hover',
  '--color-accent-text',
  '--color-accent-text-hover',
  '--color-accent-soft',
  '--color-accent-soft-border',
  '--color-on-accent',
  '--color-on-accent-hover',
  '--color-focus',
  '--color-selection',
  '--color-selection-text',
  '--color-scrim',
  '--color-success',
  '--color-success-surface',
  '--color-success-border',
  '--color-warn',
  '--color-warn-surface',
  '--color-warn-border',
  '--color-danger',
  '--color-danger-surface',
  '--color-danger-border',
] as const

/** Text/background pairs that must meet WCAG AA normal-text contrast. */
const CONTRAST_PAIRS = [
  ['body text on canvas', '--color-text', '--color-bg'],
  ['body text on surface', '--color-text', '--color-surface'],
  ['body text on raised surface', '--color-text', '--color-surface-2'],
  ['body text on chip surface', '--color-text', '--color-surface-3'],
  ['muted text on canvas', '--color-text-muted', '--color-bg'],
  ['muted text on surface', '--color-text-muted', '--color-surface'],
  ['muted text on raised surface', '--color-text-muted', '--color-surface-2'],
  ['muted text on chip surface', '--color-text-muted', '--color-surface-3'],
  ['subtle text on canvas', '--color-text-subtle', '--color-bg'],
  ['subtle text on surface', '--color-text-subtle', '--color-surface'],
  ['subtle text on raised surface', '--color-text-subtle', '--color-surface-2'],
  ['accent link on canvas', '--color-accent-text', '--color-bg'],
  ['accent link on surface', '--color-accent-text', '--color-surface'],
  ['accent link on tint', '--color-accent-text', '--color-accent-soft'],
  ['on-accent label on accent fill', '--color-on-accent', '--color-accent'],
  [
    'hover label on accent hover fill',
    '--color-on-accent-hover',
    '--color-accent-hover',
  ],
  ['success text on canvas', '--color-success', '--color-bg'],
  ['warn text on canvas', '--color-warn', '--color-bg'],
  ['danger text on canvas', '--color-danger', '--color-bg'],
  ['success text on success surface', '--color-success', '--color-success-surface'],
  ['warn text on warn surface', '--color-warn', '--color-warn-surface'],
  ['danger text on danger surface', '--color-danger', '--color-danger-surface'],
] as const

/** Non-colour tokens that make the scale complete. */
const REQUIRED_TOKENS = [
  '--font-display',
  '--font-body',
  '--font-mono',
  '--text-display-1',
  '--text-display-2',
  '--text-display-3',
  '--text-display-4',
  '--text-heading',
  '--text-body',
  '--text-small',
  '--text-mono-label',
  '--space-1',
  '--space-4',
  '--space-8',
  '--space-12',
  '--radius-card',
  '--radius-control',
  '--radius-pill',
  '--border-hairline',
  '--shadow-sm',
  '--shadow-md',
  '--shadow-lg',
  '--z-modal',
  '--duration-fast',
  '--duration-base',
  '--ease-standard',
] as const

type Declarations = Map<string, string>

/** Collect the declaration bodies of every exact block for a selector. */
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

function matchingBrace(css: string, open: number): number {
  let depth = 0
  for (let i = open; i < css.length; i += 1) {
    if (css[i] === '{') depth += 1
    if (css[i] === '}') depth -= 1
    if (depth === 0) return i
  }
  throw new Error('Unbalanced braces in tokens.css')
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

/** Resolve var(--token) chains against the theme and the global palette. */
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
    if (seen.has(name)) {
      throw new Error(`Circular var() reference at ${name} (${token})`)
    }
    seen.add(name)
    const next = theme.get(name) ?? root.get(name) ?? fallback?.trim()
    if (next === undefined) {
      throw new Error(`${token} references undefined ${name}`)
    }
    value = value.replace(reference[0], next)
  }

  return value.trim()
}

function hexToRgb(value: string): [number, number, number] {
  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value)
  if (match === null) {
    throw new Error(`Expected a hex colour, received "${value}"`)
  }
  const hex =
    match[1].length === 3
      ? match[1]
          .split('')
          .map((character) => character + character)
          .join('')
      : match[1]
  return [
    Number.parseInt(hex.slice(0, 2), 16),
    Number.parseInt(hex.slice(2, 4), 16),
    Number.parseInt(hex.slice(4, 6), 16),
  ]
}

function relativeLuminance([red, green, blue]: [number, number, number]): number {
  const linear = [red, green, blue].map((channel) => {
    const value = channel / 255
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

function contrastRatio(foreground: string, background: string): number {
  const foregroundLuminance = relativeLuminance(hexToRgb(foreground))
  const backgroundLuminance = relativeLuminance(hexToRgb(background))
  const lighter = Math.max(foregroundLuminance, backgroundLuminance)
  const darker = Math.min(foregroundLuminance, backgroundLuminance)
  return (lighter + 0.05) / (darker + 0.05)
}

const root = declarationsFor(tokensCss, ':root')
const light = declarationsFor(tokensCss, LIGHT_SELECTOR)
const autoLight = declarationsFor(tokensCss, AUTO_LIGHT_SELECTOR)

describe('TrialScope tokens', () => {
  it('defines every semantic colour token in both themes', () => {
    // Guard against a parser that silently matches nothing.
    expect(root.size).toBeGreaterThan(SEMANTIC_COLOR_TOKENS.length)
    expect(light.size).toBeGreaterThanOrEqual(SEMANTIC_COLOR_TOKENS.length)
    expect(autoLight.size).toBeGreaterThanOrEqual(SEMANTIC_COLOR_TOKENS.length)

    const missing: string[] = []
    const themes: Array<[string, Declarations]> = [
      ['dark (:root)', root],
      ['light ([data-theme="light"])', light],
      ['light (prefers-color-scheme)', autoLight],
    ]

    for (const [name, declarations] of themes) {
      for (const token of SEMANTIC_COLOR_TOKENS) {
        if (!declarations.has(token)) missing.push(`${name}: ${token}`)
      }
    }

    expect(missing).toEqual([])
  })

  it('keeps the explicit and OS-preference light blocks identical', () => {
    const drift = SEMANTIC_COLOR_TOKENS.filter(
      (token) => light.get(token) !== autoLight.get(token),
    ).map(
      (token) =>
        `${token}: explicit=${light.get(token)} auto=${autoLight.get(token)}`,
    )

    expect(drift).toEqual([])
  })

  it('meets WCAG AA (4.5:1) for text/background pairs in both themes', () => {
    const failures: string[] = []

    for (const [themeName, theme] of [
      ['dark', root],
      ['light', light],
    ] as const) {
      for (const [label, foregroundToken, backgroundToken] of CONTRAST_PAIRS) {
        const foreground = resolveToken(foregroundToken, theme, root)
        const background = resolveToken(backgroundToken, theme, root)
        const ratio = contrastRatio(foreground, background)
        if (ratio < 4.5) {
          failures.push(
            `${themeName} ${label}: ${ratio.toFixed(2)}:1 (${foreground} on ${background})`,
          )
        }
      }
    }

    expect(failures).toEqual([])
  })

  it('ships the full type, space, radius, border, shadow and motion scales', () => {
    const missing = REQUIRED_TOKENS.filter(
      (token) => (root.get(token) ?? '') === '',
    )
    expect(missing).toEqual([])

    // The radius contract: flat cards, slightly rounded controls.
    expect(root.get('--radius-card')).toBe('0')
    expect(root.get('--radius-control')).toBe('4px')

    // Font choices are wired through tokens, not hard-coded per component.
    expect(root.get('--font-display')).toContain('Archivo Variable')
    expect(root.get('--font-mono')).toContain('JetBrains Mono Variable')
  })
})
