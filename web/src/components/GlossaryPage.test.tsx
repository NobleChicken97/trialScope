import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { REFERENCE_TERMS, referenceById } from '../lib/referenceTerms'
import { referenceHref } from '../lib/reference'
import { GlossaryPage } from './GlossaryPage'

/** The page's term entry, found by its stable anchor id. */
function termEntry(id: string): HTMLElement {
  const entry = document.getElementById(`term-${id}`)
  expect(entry, `missing #term-${id}`).not.toBeNull()
  return entry as HTMLElement
}

/** Uppercase first letter of a label, the page's grouping key. */
function letterOf(label: string): string {
  return label.charAt(0).toUpperCase()
}

describe('GlossaryPage', () => {
  it('renders every curated term with a stable anchor each', () => {
    render(
      <main>
        <GlossaryPage />
      </main>,
    )

    expect(REFERENCE_TERMS.length).toBeGreaterThanOrEqual(45)
    for (const term of REFERENCE_TERMS) {
      expect(
        screen.getByRole('heading', { level: 3, name: term.label }),
      ).toBeInTheDocument()
      expect(termEntry(term.id)).toHaveTextContent(term.definition)
    }

    // Every id on the page is unique, so anchors cannot land on the wrong term.
    const ids = Array.from(document.querySelectorAll('[id]'), (node) => node.id)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('cites every definition with a new-tab source link', () => {
    render(<GlossaryPage />)

    for (const term of REFERENCE_TERMS) {
      const link = within(termEntry(term.id)).getByRole('link', {
        name: `${term.source} ↗`,
      })
      expect(link).toHaveAttribute('href', term.url)
      expect(link).toHaveAttribute('target', '_blank')
      expect(link).toHaveAttribute('rel', 'noreferrer noopener')
    }
  })

  it('links every curated related term to its section anchor', () => {
    render(<GlossaryPage />)

    let relatedCount = 0
    for (const term of REFERENCE_TERMS) {
      const expected = (term.related ?? []).filter(
        (id) => referenceById(id) !== undefined,
      )
      const anchors = Array.from(
        within(termEntry(term.id)).queryAllByRole('link'),
      ).filter((link) => link.getAttribute('href')?.startsWith('#term-'))

      expect(anchors).toHaveLength(expected.length)
      expect(anchors.map((link) => link.getAttribute('href'))).toEqual(
        expected.map((id) => `#term-${id}`),
      )
      relatedCount += expected.length
    }

    // The curated vocabulary does carry a real related-term web.
    expect(relatedCount).toBeGreaterThan(0)
    expect(
      within(termEntry('cancer')).getByRole('link', { name: 'Chemotherapy' }),
    ).toHaveAttribute('href', '#term-chemotherapy')
  })

  it('offers a search link for every term', () => {
    render(<GlossaryPage />)

    for (const term of REFERENCE_TERMS) {
      const link = within(termEntry(term.id)).getByRole('link', {
        name: `Search trials for ${term.label}`,
      })
      expect(link).toHaveAttribute('href', referenceHref(term))
    }
  })

  it('groups terms under non-empty A-Z headings in order', () => {
    render(<GlossaryPage />)

    const letters = Array.from(
      new Set(REFERENCE_TERMS.map((term) => letterOf(term.label))),
    ).sort((a, b) => a.localeCompare(b, 'en'))

    const headings = screen
      .getAllByRole('heading', { level: 2 })
      .map((heading) => heading.textContent)
      .filter((name) => name !== null && /^[A-Z]$/.test(name))
    expect(headings).toEqual(letters)

    const index = screen.getByRole('navigation', { name: 'Glossary index' })
    const links = within(index).getAllByRole('link')
    expect(links.map((link) => link.textContent)).toEqual(letters)
    for (const link of links) {
      const target = link.getAttribute('href')
      expect(target).not.toBeNull()
      expect(document.getElementById((target ?? '').slice(1))).not.toBeNull()
    }

    // No empty groups: a letter with no terms has no heading and no index link.
    const used = new Set(REFERENCE_TERMS.map((term) => letterOf(term.label)))
    const missing = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'
      .split('')
      .find((letter) => !used.has(letter))
    expect(missing).toBeDefined()
    expect(
      screen.queryByRole('heading', { level: 2, name: missing }),
    ).toBeNull()
    expect(within(index).queryByRole('link', { name: missing })).toBeNull()
  })

  it('states the non-medical-advice note near the top and at the end', () => {
    render(<GlossaryPage />)

    expect(document.querySelector('.glossary-notice')?.textContent).toMatch(
      /not medical advice/i,
    )
    expect(screen.getByText(/Definitions are paraphrases/i)).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Not medical advice' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: /Search trials for a condition/i }),
    ).toHaveAttribute('href', '/')
  })

  it('passes axe in a page outline', async () => {
    const { container } = render(
      <main>
        <GlossaryPage />
      </main>,
    )

    await expectNoA11yViolations(container)
  })
})
