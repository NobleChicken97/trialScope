import { routeHref } from '../lib/router'

/**
 * About page: what browsPriv is, its safety and independence statements,
 * data attribution, a limitations summary and links (PRD section 7.8,
 * docs/about.md, docs/safety.md).
 */
export function AboutPage() {
  return (
    <section className="about-page" aria-labelledby="about-heading">
      <h1 id="about-heading">About browsPriv</h1>

      <section aria-labelledby="about-what">
        <h2 id="about-what">What this is</h2>
        <p>
          browsPriv is a from-scratch search and eligibility-matching engine
          over the public ClinicalTrials.gov registry. It builds its own
          inverted index, ranks with BM25F-style scoring, parses each trial's
          free-text inclusion and exclusion criteria into structured rules, and
          matches a described profile against them - explaining every ranking
          and every criterion.
        </p>
        <p>
          Quality is measured on judged biomedical collections and published
          with its caveats, including where the engine loses. Use{' '}
          <a href={routeHref('search')}>Search</a> to find trials by text and{' '}
          <a href={routeHref('match')}>Match</a> to check a profile against
          trial criteria.
        </p>
      </section>

      <section aria-labelledby="about-safety">
        <h2 id="about-safety">Safety</h2>
        <p>
          <strong>
            Informational and educational project. Not a medical device and not
            medical advice.
          </strong>{' '}
          browsPriv does not diagnose, advise on treatment or recommend
          treatments. Matching always keeps the uncertainty: a trial may be
          eligible based on the information provided. The official registry
          entry and the trial contact are the authority for any trial, and a
          clinician decides what, if anything, applies to a person.
        </p>
      </section>

      <section aria-labelledby="about-independence">
        <h2 id="about-independence">Independence</h2>
        <p>
          browsPriv is an independent personal project, built with public data
          and its own code. It is not affiliated with any company or sponsor.
        </p>
      </section>

      <section aria-labelledby="about-data">
        <h2 id="about-data">Data attribution</h2>
        <p>
          Trial data comes from{' '}
          <a href="https://clinicaltrials.gov/">ClinicalTrials.gov</a>, a
          service of the U.S. National Library of Medicine at the National
          Institutes of Health. browsPriv is not endorsed by or affiliated with
          ClinicalTrials.gov or NLM. The registry entry is the authority for
          every trial shown here.
        </p>
      </section>

      <section aria-labelledby="about-limits">
        <h2 id="about-limits">Limitations</h2>
        <ul>
          <li>
            The demo runs on a pinned sample of ClinicalTrials.gov, not the
            full registry, and covers English-language records from that
            registry only.
          </li>
          <li>
            Registry coverage is uneven and skews toward some populations,
            conditions and regions; results inherit that skew and no fairness
            property is claimed.
          </li>
          <li>
            Many eligibility criteria cannot be parsed automatically. They are
            kept and reported as unknown - never dropped - so verdicts stay
            conservative: unknown criteria reduce confidence, they never
            exclude a trial.
          </li>
          <li>
            Matching has not been evaluated on official TREC patient-to-trial
            judgments yet, and criterion-level accuracy numbers are still
            being measured.
          </li>
          <li>
            Not a medical device, and no regulatory compliance (HIPAA, GxP or
            similar) is claimed.
          </li>
        </ul>
      </section>

      <section aria-labelledby="about-privacy">
        <h2 id="about-privacy">Privacy</h2>
        <p>
          Profiles are processed in memory for one request and are never
          stored. Do not enter names or identifying information. Logs carry
          request counts and timing, never profile text.
        </p>
      </section>

      <section aria-labelledby="about-links">
        <h2 id="about-links">Links</h2>
        <ul className="about-links">
          <li>
            <a href="https://clinicaltrials.gov/">ClinicalTrials.gov</a> - the
            public trial registry.
          </li>
          <li>
            <a href="https://clinicaltrials.gov/data-api/api">
              ClinicalTrials.gov API
            </a>{' '}
            - the source of the trial records.
          </li>
          <li>
            <a href={routeHref('search')}>Search trials</a>
          </li>
          <li>
            <a href={routeHref('match')}>Match a profile</a>
          </li>
        </ul>
      </section>
    </section>
  )
}
