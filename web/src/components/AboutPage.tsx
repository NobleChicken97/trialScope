import { routeHref } from '../lib/router'
import { ArchitectureDiagram } from './ArchitectureDiagram'

type BenchmarkRow = {
  metric: string
  value: string
  source: string
}

type BenchmarkGroup = {
  label: string
  rows: readonly BenchmarkRow[]
}

/**
 * Measured numbers only, copied from docs/benchmarks/summary.md (the
 * authoritative summary). Metric, value and source strings are kept verbatim
 * so AboutPageRedesign.test.ts can check every table cell against that file.
 * Nothing here is rounded or extrapolated.
 */
const BENCHMARK_GROUPS: readonly BenchmarkGroup[] = [
  {
    label: 'Retrieval',
    rows: [
      {
        metric: 'nDCG@10, nfcorpus, ours (plain BM25, Porter)',
        value: '0.3096',
        source: 'docs/benchmarks/ours-vs-lucene.md',
      },
      {
        metric: 'nDCG@10, nfcorpus, Lucene BM25',
        value: '0.3218',
        source: 'docs/benchmarks/lucene-baseline.md',
      },
      {
        metric: 'nDCG@10, scifact, ours (plain BM25, Porter)',
        value: '0.6715',
        source: 'docs/benchmarks/ours-vs-lucene.md',
      },
      {
        metric: 'nDCG@10, scifact, Lucene BM25',
        value: '0.6789',
        source: 'docs/benchmarks/lucene-baseline.md',
      },
      {
        metric: 'nDCG@10, nfcorpus, ours - Lucene (paired 95% CI)',
        value:
          '-0.0122 [-0.023, -0.003], p=0.0103 (Holm 0.0515: not significant after correction)',
        source: 'docs/benchmarks/ours-vs-lucene.md',
      },
      {
        metric: 'nDCG@10, scifact, ours - Lucene (paired 95% CI)',
        value: '-0.0074 [-0.023, 0.007], p=0.338 (not significant)',
        source: 'docs/benchmarks/ours-vs-lucene.md',
      },
      {
        metric: 'Reranker CV, scifact',
        value: '+0.0339 ± 0.0266 (t = 2.85)',
        source: 'docs/logs/CP19-v2.md',
      },
      {
        metric: 'Reranker CV, nfcorpus',
        value: 'no gain',
        source: 'docs/logs/CP19-v2.md',
      },
      {
        metric: 'Reranker transfer, nfcorpus to scifact',
        value: '-0.0979 (negative)',
        source: 'docs/logs/CP19-v2.md',
      },
      {
        metric: 'nDCG@10, CT 2021, ours shipped (1.2/0.75, deduped)',
        value: '0.4349',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric: 'nDCG@10, CT 2021, ours per-occurrence (1.2/0.75)',
        value: '0.3342',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric: 'nDCG@10, CT 2021, Lucene BM25 (1.2/0.75)',
        value: '0.3644',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric:
          'nDCG@10, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI)',
        value: '+0.0706 [+0.027, +0.115], p=0.0024',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric:
          'nDCG@10, CT 2021, ours per-occurrence - Lucene, matched 1.2/0.75 (paired 95% CI)',
        value: '-0.0302 [-0.058, -0.004], p=0.0236',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric:
          'MRR@10, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI)',
        value: '+0.1110 [+0.025, +0.200], p=0.0163',
        source: 'docs/benchmarks/trec-collections.md',
      },
      {
        metric:
          'recall@100, CT 2021, ours shipped - Lucene, matched 1.2/0.75 (paired 95% CI)',
        value: '+0.0317 [+0.011, +0.053], p=0.0055',
        source: 'docs/benchmarks/trec-collections.md',
      },
    ],
  },
  {
    label: 'Latency',
    rows: [
      {
        metric: 'Single query p50 across queries',
        value: '0.3-4.1 ms',
        source: 'docs/logs/CP8.md',
      },
      {
        metric: 'Single query p95, worst query',
        value: '8.0 ms (measured 7.98)',
        source: 'docs/logs/CP8.md',
      },
      {
        metric: 'Open-loop cached p95 at 100 rps',
        value: '0.58 ms',
        source: 'docs/benchmarks/loadtest.md',
      },
      {
        metric: 'Cache-cold p95 at 10 rps, after optimisation',
        value: '25.50 ms (was 118.75)',
        source: 'docs/benchmarks/loadtest.md',
      },
    ],
  },
  {
    label: 'Memory and index',
    rows: [
      {
        metric: 'Trials in the working index',
        value: '9,000 (API sample, snapshot 2026-12-06)',
        source: 'docs/logs/CP3.md',
      },
      {
        metric: 'Index size with positions',
        value: '24.3 MB (analyzer-unified; 21.2 MB with the splitter)',
        source: 'docs/logs/CP-PARITY.md',
      },
      {
        metric: 'Index size without positions',
        value: '20.7 MB (17.4 MB with the splitter)',
        source: 'docs/logs/CP-PARITY.md',
      },
      {
        metric: 'Positions cost',
        value: '+17.4% (was +21.3%)',
        source: 'docs/logs/CP-PARITY.md',
      },
      {
        metric: 'Server RSS at 9,000 trials',
        value: '102 MB',
        source: 'docs/logs/CP23-registry-scale.md',
      },
      {
        metric: 'Server RSS at 100,000 trials',
        value: '469 MB (was 1,381)',
        source: 'docs/logs/CP23-registry-scale.md',
      },
      {
        metric: 'Full-registry extrapolation',
        value: '~2.8 GB linear, ~1.45 GB power fit',
        source: 'docs/logs/CP23-registry-scale.md',
      },
    ],
  },
  {
    label: 'Eligibility parser',
    rows: [
      {
        metric: 'Criterion-type macro F1, annotator A',
        value: '0.778',
        source: 'docs/logs/CP14-16-parser-v2.md',
      },
      {
        metric: 'Criterion-type macro F1, annotator B',
        value: '0.789',
        source: 'docs/logs/CP14-16-parser-v2.md',
      },
      {
        metric: 'Negation accuracy',
        value: '96.0-96.4%',
        source: 'docs/logs/CP14-16-parser-v2.md',
      },
      {
        metric: 'Condition slot recall',
        value: '0.49',
        source: 'docs/logs/CP14-16-parser-v2.md',
      },
      {
        metric: 'Calibration ECE',
        value: '0.013-0.022',
        source: 'docs/logs/CP14-16-parser-v2.md',
      },
    ],
  },
  {
    label: 'Tests at v1.1',
    rows: [
      {
        metric: 'Rust',
        value: '323 (plus the ignored 100k differential)',
        source: 'docs/logs/CP-TEST.md',
      },
      {
        metric: 'Python',
        value: '352',
        source: 'docs/logs/CP-TEST-PY-WEB.md',
      },
      {
        metric: 'Web',
        value: '139',
        source: 'docs/logs/CP18.md',
      },
    ],
  },
]

/**
 * About page: an editorial long-read in seven ruled sections. Content follows
 * the PRD (section 7.8), docs/about.md, docs/safety.md and the authoritative
 * measurements in docs/benchmarks/summary.md. The "Where it loses" section is
 * deliberately as prominent as the win: the shipped result is a query-weighting
 * policy effect, not a better ranking formula.
 */
export function AboutPage() {
  return (
    <article className="about-page" aria-labelledby="about-heading">
      <div className="about-hero">
        <p className="mono-label about-hero__kicker">TRIALSCOPE / ABOUT</p>
        <h1 className="about-hero__title" id="about-heading">
          About TrialScope
        </h1>
        <p className="about-hero__statement">
          A search engine for clinical trials, measured in the open.
        </p>
        <p className="about-hero__lede">
          TrialScope reads the public ClinicalTrials.gov registry, builds its
          own inverted index, ranks with BM25F-style scoring, parses free-text
          inclusion and exclusion criteria into structured rules, and matches a
          described profile against them. It shows every ranking and every
          criterion - and it publishes where it loses.
        </p>
      </div>

      <section
        className="about-section about-plain"
        aria-labelledby="about-plain"
        data-reveal=""
      >
        <p className="mono-label about-section__label">IN PLAIN LANGUAGE</p>
        <div className="about-section__body">
          <h2 id="about-plain">In plain language</h2>
          <p className="about-prose about-prose--lede">
            <strong>The problem:</strong> ClinicalTrials.gov records are long
            and written in research language.
          </p>
          <p className="about-prose">
            <strong>What TrialScope does:</strong> it rearranges those public
            records into search results and a trial brief. It parses inclusion
            and exclusion rules, and shows which criteria a described profile
            appears to meet, violate or leave unknown.
          </p>
          <ul className="about-plain__list">
            <li>
              <a href={routeHref('search')}>Search</a> finds trials by text.
            </li>
            <li>
              <a href={routeHref('match')}>Match</a> checks a described profile
              against trial criteria.
            </li>
            <li>
              <a href={routeHref('glossary')}>Glossary</a> defines the words
              used in criteria.
            </li>
            <li>
              <a href={routeHref('info')}>Info</a> shows what is indexed, how
              a query moves and how fast it answers.
            </li>
          </ul>
          <p className="about-prose">
            <strong>What it does not do:</strong> it does not decide whether you
            can join a trial, diagnose, treat or give medical advice. The study
            team and the registry entry are the authority.
          </p>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-what"
        data-reveal=""
      >
        <p className="mono-label about-section__label">01 / What it is</p>
        <div className="about-section__body">
          <h2 id="about-what">What it is</h2>
          <p className="about-prose about-prose--lede">
            A from-scratch search and eligibility-matching engine over the
            public ClinicalTrials.gov registry. No external search service:
            the index, the ranking, the parser and the explanations are this
            project's own code.
          </p>
          <p className="about-prose">
            Quality is measured on judged biomedical collections and published
            with its caveats, including where the engine loses. Use{' '}
            <a href={routeHref('search')}>Search</a> to find trials by text and{' '}
            <a href={routeHref('match')}>Match</a> to check a profile against
            trial criteria.
          </p>

          <div className="about-figure">
            <p className="mono-label about-figure__label">FIG. 02 / SYSTEM</p>
            <ArchitectureDiagram />
          </div>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-measured"
        data-reveal=""
      >
        <p className="mono-label about-section__label">
          02 / How it is measured
        </p>
        <div className="about-section__body">
          <h2 id="about-measured">How it is measured</h2>
          <p className="about-prose">
            Measurements run on the development machine: WSL2 Ubuntu on
            Windows, Intel i5-10300H (4C/8T), 16GB host RAM, unless stated
            otherwise. Every retrieval number is a mean over judged queries.
            Every comparison carries a query-level interval and a paired test:
            a paired bootstrap over queries, a sign-flip permutation test, and
            Holm-Bonferroni / Benjamini-Hochberg correction for multiple
            comparisons. A gap without an interval is not a result.
          </p>
          <p className="about-prose">
            TREC Clinical Trials 2021 is scored in BEIR layout: 375,580
            documents, 75 judged queries and 35,832 judgments, with Anserini
            2.4.0 Lucene BM25 as the baseline. "Shipped" scores a repeated
            query term once, as the server does; "per-occurrence" weights
            query-term frequency the way Lucene's BoostQuery(term, count) does.
          </p>

          <div
            className="measured-table-wrap"
            role="region"
            aria-label="Measured benchmarks table, scrollable"
            tabIndex={0}
          >
            <table className="measured-table">
              <caption>
                Measured benchmarks: ours vs baselines. Values are copied from
                docs/benchmarks/summary.md, the source of record.
              </caption>
              <thead>
                <tr>
                  <th scope="col">Metric</th>
                  <th scope="col">Value</th>
                  <th scope="col">Source</th>
                </tr>
              </thead>
              {BENCHMARK_GROUPS.map((group) => (
                <tbody key={group.label}>
                  <tr className="measured-table__group-row">
                    <th scope="rowgroup" colSpan={3}>
                      {group.label}
                    </th>
                  </tr>
                  {group.rows.map((row) => (
                    <tr key={`${group.label}-${row.metric}`}>
                      <th scope="row">{row.metric}</th>
                      <td className="measured-table__value">{row.value}</td>
                      <td className="measured-table__source">
                        <code>{row.source}</code>
                      </td>
                    </tr>
                  ))}
                </tbody>
              ))}
            </table>
          </div>

          <p className="measured-table__note">
            Reranker rows were measured on candidate pools produced before the
            2026-12-09 duplicate-term change, and are not re-measured against
            the new BM25 baseline. Test counts are the v1.1 snapshot; run
            cargo test --workspace, pytest python/tests and npm test for
            current counts.
          </p>
        </div>
      </section>

      <section
        className="about-section about-loss"
        aria-labelledby="about-loss"
        data-reveal=""
      >
        <p className="mono-label about-section__label">03 / Where it loses</p>
        <div className="about-section__body">
          <h2 id="about-loss">Where it loses</h2>
          <p className="about-loss__lede">
            The shipped system beats Lucene at matched 1.2/0.75 weighting on
            TREC CT 2021 by <strong>+0.0706 nDCG@10</strong> (p=0.0024). That
            is a query-weighting policy difference, not a better BM25 formula:
            the shipped system scores a repeated query term once. At equal
            query weighting the engine is <strong>0.0302 behind</strong>{' '}
            (p=0.0236). On nfcorpus it is 0.0122 behind (p=0.0103; Holm
            0.0515, so not significant after correction); scifact is a tie at
            -0.0074 (p=0.338).
          </p>

          <div className="loss-grid">
            <article className="loss-card loss-card--win">
              <p className="mono-label loss-card__kicker">
                TREC CT 2021 / shipped
              </p>
              <h3>Shipped weighting</h3>
              <p className="loss-card__figure">+0.0706</p>
              <p className="loss-card__compare">0.4349 ours / 0.3644 Lucene</p>
              <p className="mono-label loss-card__detail">
                p=0.0024 / 95% CI [+0.027, +0.115]
              </p>
              <p className="loss-card__note">
                A win from dropping query-term repetition. The ranking formula
                is not better than Lucene's.
              </p>
            </article>

            <article className="loss-card">
              <p className="mono-label loss-card__kicker">
                TREC CT 2021 / equal weighting
              </p>
              <h3>Per-occurrence</h3>
              <p className="loss-card__figure loss-card__figure--down">
                -0.0302
              </p>
              <p className="loss-card__compare">0.3342 ours / 0.3644 Lucene</p>
              <p className="mono-label loss-card__detail">
                p=0.0236 / 95% CI [-0.058, -0.004]
              </p>
              <p className="loss-card__note">
                At Lucene's own query weighting, the engine is behind.
              </p>
            </article>

            <article className="loss-card">
              <p className="mono-label loss-card__kicker">BEIR / nfcorpus</p>
              <h3>nfcorpus</h3>
              <p className="loss-card__figure loss-card__figure--down">
                -0.0122
              </p>
              <p className="loss-card__compare">0.3096 ours / 0.3218 Lucene</p>
              <p className="mono-label loss-card__detail">
                p=0.0103 / Holm 0.0515 / 95% CI [-0.023, -0.003]
              </p>
              <p className="loss-card__note">
                Behind, and not significant after multiple-comparison
                correction.
              </p>
            </article>

            <article className="loss-card">
              <p className="mono-label loss-card__kicker">BEIR / scifact</p>
              <h3>scifact</h3>
              <p className="loss-card__figure loss-card__figure--down">
                -0.0074
              </p>
              <p className="loss-card__compare">0.6715 ours / 0.6789 Lucene</p>
              <p className="mono-label loss-card__detail">
                p=0.338 / 95% CI [-0.023, 0.007]
              </p>
              <p className="loss-card__note">
                A tie: the interval spans zero and the difference is not
                significant.
              </p>
            </article>

            <article className="loss-card">
              <p className="mono-label loss-card__kicker">
                Eligibility / TREC-PM 2019
              </p>
              <h3>Matching</h3>
              <p className="loss-card__figure loss-card__figure--down">
                0.0755
              </p>
              <p className="loss-card__compare">
                F1 vs a 0.072 always-eligible baseline
              </p>
              <p className="mono-label loss-card__detail">
                12,994 judged pairs / precision 0.039
              </p>
              <p className="loss-card__note">
                The verdict does not rank: a trial in the likely-eligible group
                is about as likely to be eligible as one in the
                likely-ineligible group. What it does do is exclude safely -
                0.41% false exclusions, 99.7% exclusion precision - after
                over-broad condition slots, <code>non-</code> splitting, age
                bounds read from non-age text and generic negated slots were
                fixed. Treat it as a filter, not a recommendation.
              </p>
            </article>
          </div>

          <p className="about-loss__note">
            Re-baseline note: the pre-unification nfcorpus run reported -0.0126
            (p=0.0026) in docs/benchmarks/ours-vs-lucene.md. That is history,
            not the current result: the post-unification row above (-0.0122,
            p=0.0103, Holm 0.0515) is the one in the summary.
          </p>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-safety"
        data-reveal=""
      >
        <p className="mono-label about-section__label">04 / Safety</p>
        <div className="about-section__body">
          <h2 id="about-safety">Safety</h2>
          <div className="about-notice">
            <p className="about-notice__lead">
              <strong>
                Informational and educational project. Not a medical device and
                not medical advice.
              </strong>
            </p>
            <p>
              TrialScope does not diagnose, advise on treatment or recommend
              treatments. Matching always keeps the uncertainty: a trial may be
              eligible based on the information provided. The official registry
              entry and the trial contact are the authority for any trial, and
              a clinician decides what, if anything, applies to a person.
            </p>
          </div>
          <h3 className="about-subhead mono-label">Privacy</h3>
          <p className="about-prose">
            Profiles are processed in memory for one request and are never
            stored. Do not enter names or identifying information. Logs carry
            request counts and timing, never profile text.
          </p>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-independence"
        data-reveal=""
      >
        <p className="mono-label about-section__label">05 / Independence</p>
        <div className="about-section__body">
          <h2 id="about-independence">Independence</h2>
          <p className="about-pullquote">
            TrialScope is an independent personal project, built with public
            data and its own code. It is not affiliated with any company or
            sponsor.
          </p>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-data"
        data-reveal=""
      >
        <p className="mono-label about-section__label">06 / Data</p>
        <div className="about-section__body">
          <h2 id="about-data">Data attribution</h2>
          <p className="about-prose">
            Trial data comes from{' '}
            <a href="https://clinicaltrials.gov/">ClinicalTrials.gov</a>, a
            service of the U.S. National Library of Medicine at the National
            Institutes of Health. TrialScope is not endorsed by or affiliated
            with ClinicalTrials.gov or NLM. The registry entry is the authority
            for every trial shown here.
          </p>
          <ul className="about-links">
            <li>
              <a href="https://clinicaltrials.gov/">ClinicalTrials.gov</a>
              <span> - the public trial registry.</span>
            </li>
            <li>
              <a href="https://clinicaltrials.gov/data-api/api">
                ClinicalTrials.gov API
              </a>
              <span> - the source of the trial records.</span>
            </li>
            <li>
              <a href={routeHref('search')}>Search trials</a>
              <span> - text search over the index.</span>
            </li>
            <li>
              <a href={routeHref('match')}>Match a profile</a>
              <span> - rule-level eligibility checks.</span>
            </li>
          </ul>
        </div>
      </section>

      <section
        className="about-section"
        aria-labelledby="about-limits"
        data-reveal=""
      >
        <p className="mono-label about-section__label">07 / Limits</p>
        <div className="about-section__body">
          <h2 id="about-limits">Limitations</h2>
          <ol className="about-limits">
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
              Many eligibility criteria cannot be parsed automatically. They
              are kept and reported as unknown - never dropped - so verdicts
              stay conservative: unknown criteria reduce confidence, they never
              exclude a trial.
            </li>
            <li>
              Matching is scored on official TREC-PM 2019 patient-to-trial
              judgments (12,994 pairs), but those grades mark a pair as
              relevant or not, not eligible or excluded, so no public
              collection validates an eligibility verdict. Parser quality is
              measured against LLM-proxy labels, not adjudicated clinical
              ground truth.
            </li>
            <li>
              Not a medical device, and no regulatory compliance (HIPAA, GxP or
              similar) is claimed.
            </li>
          </ol>
        </div>
      </section>
    </article>
  )
}
