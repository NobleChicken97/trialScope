import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Stylesheet contract for the compact result table (design track T10).
 *
 * jsdom cannot measure layout, so the guarantee is written down here: the
 * table is wider than a phone, but every pixel of that width lives inside the
 * labelled `.compact-results` scroll region. The page itself must not become
 * the scroll container, so every ancestor that participates in the results
 * grid keeps `min-width: 0` and the strip/chip rows wrap rather than push.
 */
const here = dirname(fileURLToPath(import.meta.url))
const appCss = readFileSync(join(here, '../App.css'), 'utf8')
const baseCss = readFileSync(join(here, 'base.css'), 'utf8')

/** Body of the first rule whose selector list starts with `selector`. */
function ruleBody(css: string, selector: string): string {
  const start = css.indexOf(selector)
  expect(start, `missing rule ${selector}`).toBeGreaterThan(-1)
  const open = css.indexOf('{', start)
  const close = css.indexOf('}', open)
  expect(open, `missing body for ${selector}`).toBeGreaterThan(-1)
  expect(close, `unclosed rule ${selector}`).toBeGreaterThan(open)
  return css.slice(open + 1, close)
}

describe('compact result table containment', () => {
  it('scrolls sideways inside a width-capped, focusable region', () => {
    const region = ruleBody(appCss, '.compact-results {')
    expect(region).toMatch(/max-width:\s*100%/)
    expect(region).toMatch(/overflow-x:\s*auto/)
    expect(region).toMatch(/overscroll-behavior-inline:\s*contain/)

    const table = ruleBody(appCss, '.compact-table {')
    expect(table).toMatch(/width:\s*100%/)
    expect(table).toMatch(/min-width:\s*44rem/)
  })

  it('keeps every results ancestor shrinkable', () => {
    expect(ruleBody(appCss, '.results-column {')).toMatch(/min-width:\s*0/)
    expect(ruleBody(appCss, '.result-card__body {')).toMatch(/min-width:\s*0/)
    expect(ruleBody(appCss, '.trial-spec {')).toMatch(/min-width:\s*0/)
  })

  it('wraps the new rows instead of forcing a minimum page width', () => {
    expect(ruleBody(appCss, '.chip-row {')).toMatch(/flex-wrap:\s*wrap/)
    expect(ruleBody(appCss, '.result-view {')).toMatch(/flex-wrap:\s*wrap/)
    expect(ruleBody(appCss, '.fact-strip {')).toMatch(
      /grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\)/,
    )
  })

  it('keeps the document-level clip guard, not a hidden overflow bar', () => {
    // `clip` does not create a scroll container; the guard exists for the
    // full-bleed accent band. A switch to `hidden`/`auto` would hide a real
    // overflow instead of fixing it, so the contract pins `clip`.
    expect(ruleBody(baseCss, 'body {')).toMatch(/overflow-x:\s*clip/)
    expect(baseCss).not.toMatch(/body\s*\{[^}]*overflow-x:\s*(hidden|auto)/s)
  })

  it('prints the disclosure bodies that are collapsed on screen', () => {
    const print = appCss.slice(appCss.indexOf('@media print'))
    expect(print).toMatch(
      /\.trial-disclosure > p,[^{]*\.outcome-description > p\s*\{[^}]*display:\s*block/s,
    )
  })
})
