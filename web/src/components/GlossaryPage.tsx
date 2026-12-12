/**
 * Glossary page: every curated reference term as a cited, alphabetical entry.
 *
 * This is the indexable surface of the vocabulary that the trial sheet uses
 * inline (T11). Definitions are copied verbatim from `lib/referenceTerms.ts`
 * (neutral paraphrases); the source link is the authority. Nothing here
 * diagnoses, treats or advises, and no wording is added beyond the curated
 * definitions.
 */
import { REFERENCE_TERMS, referenceById } from '../lib/referenceTerms'
import type { ReferenceTerm } from '../lib/referenceTerms'
import { referenceHref } from '../lib/reference'
import { routeHref } from '../lib/router'

interface GlossaryGroup {
  /** Uppercase first letter shared by the group's labels. */
  letter: string
  terms: readonly ReferenceTerm[]
}

/** Terms grouped by first letter, both levels sorted A-Z. */
const GLOSSARY_GROUPS: readonly GlossaryGroup[] = (() => {
  const byLetter = new Map<string, ReferenceTerm[]>()
  for (const term of REFERENCE_TERMS) {
    const letter = term.label.charAt(0).toUpperCase()
    const bucket = byLetter.get(letter)
    if (bucket === undefined) {
      byLetter.set(letter, [term])
    } else {
      bucket.push(term)
    }
  }
  return Array.from(byLetter, ([letter, terms]) => ({
    letter,
    terms: terms.sort((a, b) => a.label.localeCompare(b.label, 'en')),
  })).sort((a, b) => a.letter.localeCompare(b.letter, 'en'))
})()

/** Related entries of one term, skipping ids that no longer exist. */
function relatedTerms(term: ReferenceTerm): ReferenceTerm[] {
  return (term.related ?? [])
    .map((id) => referenceById(id))
    .filter((item): item is ReferenceTerm => item !== undefined)
}

/** Stable in-page id of a term entry. */
function termAnchor(id: string): string {
  return `term-${id}`
}

/** Page heading and anchor for one letter group. */
function letterAnchor(letter: string): string {
  return `glossary-letter-${letter.toLowerCase()}`
}

export function GlossaryPage() {
  return (
    <article className="glossary-page" aria-labelledby="glossary-heading">
      <header className="glossary-hero">
        <p className="mono-label glossary-hero__kicker">
          TRIALSCOPE / GLOSSARY
        </p>
        <h1 className="glossary-hero__title" id="glossary-heading">
          Glossary of trial and health terms
        </h1>
        <p className="glossary-hero__statement">
          The words a trial sheet uses, defined and cited.
        </p>
        <p className="glossary-hero__lede">
          Every definition below is a short, neutral paraphrase of a public
          consumer-health source from the NCI or MedlinePlus. The linked source
          is the authority. This page is general reference for reading trial
          criteria, not medical advice.
        </p>
      </header>

      <p className="glossary-notice">
        <strong>Not medical advice.</strong> Definitions are paraphrases, not
        diagnoses or treatment guidance. A trial&rsquo;s own study team decides
        what its criteria mean for a person.
      </p>

      <nav className="glossary-index" aria-label="Glossary index">
        <p className="mono-label glossary-index__label">
          A&ndash;Z index / {REFERENCE_TERMS.length} terms
        </p>
        <ul className="glossary-index__list">
          {GLOSSARY_GROUPS.map((group) => (
            <li key={group.letter}>
              <a
                className="glossary-index__link"
                href={`#${letterAnchor(group.letter)}`}
              >
                {group.letter}
              </a>
            </li>
          ))}
        </ul>
      </nav>

      <div className="glossary-groups">
        {GLOSSARY_GROUPS.map((group) => (
          <section
            key={group.letter}
            className="glossary-group"
            aria-labelledby={letterAnchor(group.letter)}
          >
            <h2
              className="glossary-group__letter"
              id={letterAnchor(group.letter)}
            >
              {group.letter}
            </h2>
            <div className="glossary-group__terms">
              {group.terms.map((term) => {
                const related = relatedTerms(term)
                return (
                  <article
                    key={term.id}
                    id={termAnchor(term.id)}
                    className="glossary-term"
                  >
                    <h3 className="glossary-term__title">{term.label}</h3>
                    <p className="glossary-term__definition">
                      {term.definition}
                    </p>
                    <p className="glossary-term__source">
                      Source:{' '}
                      <a
                        href={term.url}
                        target="_blank"
                        rel="noreferrer noopener"
                      >
                        {term.source} ↗
                      </a>
                    </p>
                    {related.length > 0 && (
                      <div className="glossary-term__related">
                        <p className="mono-label glossary-term__related-label">
                          Related
                        </p>
                        <ul className="glossary-term__related-list">
                          {related.map((item) => (
                            <li key={item.id}>
                              <a href={`#${termAnchor(item.id)}`}>
                                {item.label}
                              </a>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                    <a
                      className="glossary-term__search"
                      href={referenceHref(term)}
                    >
                      Search trials for {term.label}
                      <span aria-hidden="true">→</span>
                    </a>
                  </article>
                )
              })}
            </div>
          </section>
        ))}
      </div>

      <section className="glossary-end" aria-labelledby="glossary-end-heading">
        <p className="mono-label glossary-end__label">NOTE</p>
        <h2 className="glossary-end__heading" id="glossary-end-heading">
          Not medical advice
        </h2>
        <p>
          TrialScope is an educational project. It does not diagnose
          conditions, recommend treatment or decide whether a trial is right
          for anyone. If a term here applies to you, talk to a qualified
          clinician; eligibility is always decided by the study team.
        </p>
        <p>
          <a href={routeHref('search')}>Search trials for a condition</a>
        </p>
      </section>
    </article>
  )
}
