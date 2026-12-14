import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contracts for the About page and index statistics (T6).
 *
 * jsdom cannot compute layout, so the editorial and schematic rules are
 * asserted against the shipped stylesheet, the same way the T3-T5 layout tests
 * cover their pages: ruled sections, mono figures, opaque hairline nodes, and a stats strip that is never a card.
 */
const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')

describe('about page layout contracts', () => {
  it('sets the page as ruled sections beside a mono label column', () => {
    expect(appCss).toMatch(
      /\.about-section\s*\{[^}]*grid-template-columns:\s*11rem minmax\(0, 1fr\)/s,
    )
    expect(appCss).toMatch(
      /\.about-section\s*\{[^}]*border-top:\s*var\(--border-hairline\)/s,
    )
    expect(appCss).toMatch(
      /@media \(max-width: 840px\)[\s\S]*?\.about-section\s*\{[^}]*grid-template-columns:\s*1fr/s,
    )
  })

  it('gives the loss section a stronger accent rule and display figures', () => {
    expect(appCss).toMatch(
      /\.about-loss\s*\{[^}]*border-top:\s*2px solid var\(--color-accent\)/s,
    )
    expect(appCss).toMatch(
      /\.loss-card__figure\s*\{[^}]*font-family:\s*var\(--font-display\)/s,
    )
    expect(appCss).toMatch(
      /\.loss-card--win \.loss-card__figure\s*\{[^}]*color:\s*var\(--color-accent-text\)/s,
    )
    expect(appCss).toMatch(
      /\.loss-card\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
  })

  it('renders the measured table as a ruled technical table with mono figures', () => {
    expect(appCss).toMatch(
      /\.measured-table__value\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
    expect(appCss).toMatch(
      /\.measured-table__value\s*\{[^}]*font-variant-numeric:\s*tabular-nums/s,
    )
    expect(appCss).toMatch(
      /\.measured-table thead th\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.measured-table th,\s*\n\.measured-table td\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
  })

  it('draws architecture nodes as opaque hairline boxes in mono', () => {
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-node > rect:first-child\s*\{[^}]*fill:\s*var\(--color-schematic-surface\)/s,
    )
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-node > rect:first-child\s*\{[^}]*stroke-width:\s*var\(--schematic-stroke\)/s,
    )
    expect(appCss).toMatch(
      /\.architecture-diagram \.arch-arrowhead\s*\{[^}]*fill:\s*none/s,
    )
    expect(appCss).toMatch(
      /\.architecture-diagram text\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
  })

  it('sets statistics as one ruled strip with a technical histogram', () => {
    expect(appCss).toMatch(
      /\.stats-strip\s*\{[^}]*grid-template-columns:\s*repeat\(5,\s*minmax\(0, 1fr\)\)/s,
    )
    expect(appCss).toMatch(
      /\.stats-strip\s*\{[^}]*border-top:\s*1px solid var\(--color-border-strong\)/s,
    )
    expect(appCss).toMatch(
      /\.stats-strip dt\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
    expect(appCss).toMatch(
      /\.stats-strip dt\s*\{[^}]*text-transform:\s*uppercase/s,
    )
    expect(appCss).toMatch(
      /\.latency-bar--peak \.latency-bar-fill\s*\{[^}]*background:\s*var\(--color-accent\)/s,
    )
    expect(appCss).toMatch(
      /\.latency-histogram\s*\{[^}]*border-bottom:\s*1px solid var\(--color-border-strong\)/s,
    )
  })
})
