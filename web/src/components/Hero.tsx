/**
 * Search-page hero: a numerical claim, the measured stat band, and the
 * schematic. Copy and numbers come from lib/heroCopy, which cites
 * docs/benchmarks/summary.md for every figure.
 *
 * The pipeline section and the stat band are exported separately: the info
 * page owns those signature visuals now, while this component stays the
 * editorial composition they were written for.
 */
import {
  HERO_EYEBROW_DATE,
  HERO_EYEBROW_PREFIX,
  HERO_LEDE,
  HERO_LINE_ONE,
  HERO_LINE_TWO,
  HERO_STATS,
} from '../lib/heroCopy'
import { routeHref } from '../lib/router'
import { PipelineDiagram } from './PipelineDiagram'

interface HeroProps {
  /** Moves focus to the search field below the hero. */
  onSearch: () => void
}

/** The query pipeline schematic with its FIG. 01 label. */
export function PipelineSection() {
  return (
    <section className="pipeline-section" aria-labelledby="pipeline-heading">
      <div className="container">
        <h2 id="pipeline-heading" className="visually-hidden">
          Query pipeline
        </h2>
        <p className="mono-label pipeline-section__label" aria-hidden="true">
          FIG. 01 / QUERY PATH
        </p>
        <PipelineDiagram />
      </div>
    </section>
  )
}

/** The full-bleed band of measured numbers. */
export function StatBand() {
  return (
    <section
      className="stat-band"
      aria-labelledby="stat-band-heading"
      data-reveal="rule"
    >
      <div className="stat-band__rule" aria-hidden="true" />
      <div className="container">
        <h2 id="stat-band-heading" className="visually-hidden">
          Measured performance
        </h2>
        <dl className="stat-strip">
          {HERO_STATS.map((stat) => (
            <div className="stat-strip__item" key={stat.label}>
              <dt className="stat-strip__label">{stat.label}</dt>
              <dd className="stat-strip__value">{stat.value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  )
}

/** Editorial hero, schematic under it, then the full-bleed stat band. */
export function Hero({ onSearch }: HeroProps) {
  return (
    <>
      <section className="hero" aria-labelledby="hero-title">
        <div className="container hero__inner">
          <p className="mono-label hero__eyebrow">
            {HERO_EYEBROW_PREFIX}{' '}
            <span className="hero__eyebrow-date">{HERO_EYEBROW_DATE}</span>
          </p>
          <h1 className="hero__title" id="hero-title">
            <span className="hero__line">{HERO_LINE_ONE}</span>{' '}
            <span className="hero__line">{HERO_LINE_TWO}</span>
          </h1>
          <p className="hero__lede">{HERO_LEDE}</p>
          <div className="hero__actions">
            <button type="button" className="cta" onClick={onSearch}>
              Search trials
              <span className="cta-arrow" aria-hidden="true">
                →
              </span>
            </button>
            <a className="cta-secondary" href={routeHref('about')}>
              How it works
            </a>
          </div>
        </div>
      </section>

      <PipelineSection />
      <StatBand />
    </>
  )
}
