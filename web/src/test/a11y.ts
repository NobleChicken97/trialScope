import { axe } from 'jest-axe'
import { expect } from 'vitest'

/**
 * Runs axe-core with its default rule set against a rendered container and
 * asserts that it reports zero violations.
 *
 * Choices:
 * - jest-axe over vitest-axe: vitest-axe 0.1.0 is unmaintained (last release
 *   2022) and pins an old axe-core; jest-axe only needs `expect.extend`-style
 *   matchers or the plain `axe()` function, which works unchanged on vitest 2
 *   with jsdom 25. We call `axe()` directly and assert on the result, so no
 *   matcher is registered.
 * - jsdom cannot compute layout, so layout-dependent rules (color contrast,
 *   target size) come back as "incomplete", not "violations". They are covered
 *   by manual review, not by this helper.
 * - The real index.html sets lang and title; jsdom documents do not, so the
 *   helper mirrors them to keep page-level rules (html-has-lang,
 *   document-title) meaningful instead of failing for an environment reason.
 */
export async function expectNoA11yViolations(container: Element) {
  if (document.documentElement.lang === '') {
    document.documentElement.lang = 'en'
  }
  if (document.title === '') {
    document.title = 'TrialScope'
  }
  const results = await axe(container)
  expect(formatViolations(results.violations)).toEqual([])
}

/** Readable failure output: rule id, impact and the failing nodes. */
function formatViolations(
  violations: Awaited<ReturnType<typeof axe>>['violations'],
) {
  return violations.map((violation) => ({
    rule: violation.id,
    impact: violation.impact,
    nodes: violation.nodes.map((node) => node.target.join(' ')),
  }))
}
