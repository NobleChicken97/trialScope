import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contracts for the trial detail sheet (design track T4).
 *
 * jsdom cannot compute layout or paginate, so the two-column geometry and
 * the print behaviour are asserted against the shipped stylesheet, the same
 * way styles/layout.test.ts covers the header and searchLayout.test.ts the
 * search page. The DOM side (present fields, numbering, states) lives in
 * components/TrialDetailRedesign.test.tsx.
 */
const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')

/** The stylesheet from the first desktop breakpoint onwards. */
const desktopCss = appCss.slice(appCss.indexOf('@media (min-width: 1024px)'))
/** The print rules, from the @page block to the end of the file. */
const printCss = appCss.slice(appCss.indexOf('@page {'))

describe('trial detail layout contracts', () => {
  it('sets the sheet as one column, then spec column beside content at 1024px', () => {
    expect(appCss).toMatch(/\.trial-sheet__body\s*\{[^}]*display:\s*grid/s)
    expect(desktopCss).toMatch(
      /\.trial-sheet__body\s*\{[^}]*grid-template-columns:\s*minmax\(0, 19rem\) minmax\(0, 1fr\)/s,
    )
    expect(appCss).toMatch(
      /\.spec-row\s*\{[^}]*grid-template-columns:\s*minmax\(5\.5rem, 8rem\) minmax\(0, 1fr\)/s,
    )
  })

  it('draws the sheet with hairlines, square corners and no shadow', () => {
    expect(appCss).toMatch(
      /\.modal\s*\{[^}]*border-radius:\s*var\(--radius-card\)/s,
    )
    expect(appCss).toMatch(/\.modal\s*\{[^}]*box-shadow:\s*none/s)
    expect(appCss).toMatch(
      /\.spec-row\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
    expect(appCss).toMatch(
      /\.parsed-item\s*\{[^}]*border-bottom:\s*var\(--border-hairline\)/s,
    )
    expect(appCss).toMatch(
      /\.criteria-source\s*\{[^}]*border-top:\s*1px solid var\(--color-border-strong\)/s,
    )
  })

  it('marks each parsed span without an underline and keeps the accent number', () => {
    // The parsed spans are not links, so they carry no underline at all; the
    // accent dotted underline is reserved for interactive terms.
    expect(appCss).toMatch(
      /\.criterion-mark\s*\{[^}]*border:\s*0/s,
    )
    expect(appCss).not.toMatch(
      /\.criterion-mark\s*\{[^}]*text-decoration:\s*underline/s,
    )
    expect(appCss).not.toMatch(
      /\.criterion-mark\s*\{[^}]*border-bottom:/s,
    )
    expect(appCss).not.toMatch(/\.criterion-mark\s*\{[^}]*background:\s*#/s)
    expect(appCss).toMatch(
      /\.criterion-marker\s*\{[^}]*color:\s*var\(--color-accent-text\)/s,
    )
  })

  it('sets the kind, polarity and confidence chips in mono', () => {
    expect(appCss).toMatch(
      /\.kind-badge,\s*\.polarity-badge,\s*\.confidence-chip\s*\{[^}]*font-family:\s*var\(--font-mono\)/s,
    )
    expect(appCss).toMatch(
      /\.kind-badge,\s*\.polarity-badge,\s*\.confidence-chip\s*\{[^}]*border-radius:\s*var\(--radius-pill\)/s,
    )
  })

  it('hides the page chrome and returns the sheet to the paper flow', () => {
    expect(printCss).toContain('@media print')
    expect(printCss).toMatch(
      /html,\s*body\s*\{[^}]*background:\s*#fff !important[^}]*color:\s*#000 !important/s,
    )
    expect(printCss).toMatch(/\.site-header,\s*\.site-nav,\s*\.site-footer/s)
    expect(printCss).toMatch(
      /body:has\(\.modal-backdrop\) main\s*\{[^}]*display:\s*none/s,
    )
    expect(printCss).toMatch(
      /\.modal-backdrop\s*\{[^}]*position:\s*static/s,
    )
    expect(printCss).toMatch(/\.eligibility-text\s*\{[^}]*max-height:\s*none/s)
    expect(printCss).toMatch(/\.parsed-item\s*\{[^}]*break-inside:\s*avoid/s)
  })

  it('prints the eligibility summary instead of the match chrome', () => {
    // Screen: the summary is absent.
    expect(appCss).toMatch(/\.print-summary\s*\{\s*display:\s*none/s)
    // Print: the summary replaces the form and the interactive output.
    expect(printCss).toMatch(/\.print-summary\s*\{\s*display:\s*block/s)
    expect(printCss).toMatch(
      /\.match-form,[^}]*\.match-output > \*:not\(\.print-summary\)[^}]*display:\s*none/s,
    )
    expect(printCss).toMatch(
      /\.criteria-toggle,[^}]*\.secondary-button,[^}]*\.link-button,[^}]*\.export-button[^}]*display:\s*none/s,
    )
    expect(printCss).toMatch(
      /\.print-summary__criterion\s*\{\s*break-inside:\s*avoid/s,
    )
    expect(printCss).toMatch(/\.trial-sheet__print,\s*\.modal-status/)
  })

  it('prints the trial comparison instead of the search page', () => {
    // Screen: the comparison is absent, like the eligibility summary.
    expect(appCss).toMatch(/\.print-compare\s*\{\s*display:\s*none/s)
    // Print: it replaces the hero, the filter rail and every interactive
    // child of the results column, and each trial keeps to one page.
    expect(printCss).toMatch(/\.print-compare\s*\{\s*display:\s*block/s)
    expect(printCss).toMatch(
      /\.search-hero,[^}]*\.filter-rail,[^}]*\.results-column > \*:not\(\.print-compare\)[^}]*display:\s*none/s,
    )
    expect(printCss).toMatch(
      /\.print-compare__trial\s*\{\s*break-inside:\s*avoid/s,
    )
    // The eligibility-summary print rules are untouched.
    expect(printCss).toMatch(/\.print-summary\s*\{\s*display:\s*block/s)
  })

  it('expands external links when printed', () => {
    expect(printCss).toMatch(
      /a\[href\^='http'\]::after\s*\{[^}]*content:\s*' \(' attr\(href\) '\)'/s,
    )
  })
})
