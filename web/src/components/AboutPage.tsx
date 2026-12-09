import { routeHref } from '../lib/router'
import { ArchitectureDiagram } from './ArchitectureDiagram'

type BenchmarkRow = {
  collection: string
  metric: string
  ours: string
  baseline: string
  source: string
}

/**
 * Measured numbers only, each traceable to a repository document. Ranges and
 * deltas are copied as the documents state them; nothing is extrapolated.
 */
const BENCHMARK_ROWS: readonly BenchmarkRow[] = [
  {
    collection: 'nfcorpus',
    metric: 'nDCG@10, BM25 with Porter analysis',
    ours: '0.3091',
    baseline: '0.3218 (Lucene BM25)',
    source: 'docs/benchmarks/ours-vs-lucene.md',
  },
  {
    collection: 'scifact',
    metric: 'nDCG@10, BM25 with Porter analysis',
    ours: '0.6701',
    baseline: '0.6789 (Lucene BM25)',
    source: 'docs/benchmarks/ours-vs-lucene.md',
  },
  {
    collection: 'scifact',
    metric: 'Reranker 5-fold CV gain, nDCG@10',
    ours: '+0.0339 +/- 0.0266 (t = 2.85)',
    baseline: 'nfcorpus: no measurable gain',
    source: 'docs/logs/CP19-v2.md',
  },
  {
    collection: '9,000 trials',
    metric: 'Index size with positions',
    ours: '21.2 MB',
    baseline: '17.4 MB without positions (+21.3%)',
    source: 'docs/limitations.md',
  },
  {
    collection: '9,000 trials',
    metric: 'Single-query latency (k = 10)',
    ours: 'p50 0.3-4.1 ms; p95 max 8.0 ms',
    baseline: '-',
    source: 'docs/logs/CP8.md',
  },
  {
    collection: '100 rps, open loop',
    metric: 'Cached p95 latency',
    ours: '0.58 ms',
    baseline: '-',
    source: 'docs/benchmarks/loadtest.md',
  },
  {
    collection: '9k / 100k trials',
    metric: 'Server memory (RSS)',
    ours: '102 MB / 469 MB',
    baseline: '-',
    source: 'docs/logs/CP23-registry-scale.md',
  },
  {
    collection: 'Eligibility labels',
    metric: 'Kind macro F1',
    ours: '0.778 / 0.789',
    baseline: 'LLM-proxy labels as reference',
    source: 'docs/logs/CP14-16-parser-v2.md',
  },
  {
    collection: 'Eligibility labels',
    metric: 'Calibrated ECE',
    ours: '0.013-0.022',
    baseline: 'Perfect calibration = 0',
    source: 'docs/logs/CP14-16-parser-v2.md',
  },
  {
    collection: 'Test suites',
    metric: 'Tests',
    ours: '323+ Rust; 352 Python; 80+ web',
    baseline: '-',
    source: 'cargo test / pytest / npm test',
  },
]

/**
 * About page: what TrialScope is, its safety and independence statements,
 * data attribution, a limitations summary and links (PRD section 7.8,
 * docs/about.md, docs/safety.md).
 */
export function AboutPage() {
  return (
    <section className="about-page" aria-labelledby="about-heading">
      <h1 id="about-heading">About TrialScope</h1>

      <section aria-labelledby="about-what">
        <h2 id="about-what">What this is</h2>
        <p>
          TrialScope is a from-scratch search and eligibility-matching engine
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

      <section aria-labelledby="about-architecture">
        <h2 id="about-architecture">Architecture</h2>
        <ArchitectureDiagram />
      </section>

      <section aria-labelledby="about-benchmarks">
        <h2 id="about-benchmarks">Benchmarks</h2>
        <p>
          Measured in WSL2 Ubuntu on Windows; a dash means no baseline was
          measured. Full tables and caveats are in the cited documents.
        </p>
        <div className="benchmark-table-wrap">
          <table className="benchmark-table">
            <caption>Measured benchmarks: ours vs baseline</caption>
            <thead>
              <tr>
                <th scope="col">Collection</th>
                <th scope="col">Metric</th>
                <th scope="col">Ours</th>
                <th scope="col">Baseline</th>
                <th scope="col">Source</th>
              </tr>
            </thead>
            <tbody>
              {BENCHMARK_ROWS.map((row) => (
                <tr key={`${row.collection}-${row.metric}`}>
                  <th scope="row">{row.collection}</th>
                  <td>{row.metric}</td>
                  <td>{row.ours}</td>
                  <td>{row.baseline}</td>
                  <td>
                    <code>{row.source}</code>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <section aria-labelledby="about-safety">
        <h2 id="about-safety">Safety</h2>
        <p>
          <strong>
            Informational and educational project. Not a medical device and not
            medical advice.
          </strong>{' '}
          TrialScope does not diagnose, advise on treatment or recommend
          treatments. Matching always keeps the uncertainty: a trial may be
          eligible based on the information provided. The official registry
          entry and the trial contact are the authority for any trial, and a
          clinician decides what, if anything, applies to a person.
        </p>
      </section>

      <section aria-labelledby="about-independence">
        <h2 id="about-independence">Independence</h2>
        <p>
          TrialScope is an independent personal project, built with public data
          and its own code. It is not affiliated with any company or sponsor.
        </p>
      </section>

      <section aria-labelledby="about-data">
        <h2 id="about-data">Data attribution</h2>
        <p>
          Trial data comes from{' '}
          <a href="https://clinicaltrials.gov/">ClinicalTrials.gov</a>, a
          service of the U.S. National Library of Medicine at the National
          Institutes of Health. TrialScope is not endorsed by or affiliated with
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
