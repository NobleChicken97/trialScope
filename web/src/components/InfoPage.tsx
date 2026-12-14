/**
 * Data and statistics: the page that owns the measured numbers.
 *
 * The search page is search-first, so the query pipeline, the stat band and
 * the live StatsPanel moved here. Every figure comes from `HERO_STATS` or
 * `GET /api/v1/stats`; nothing on this page is invented.
 */
import { routeHref } from '../lib/router'
import { PipelineSection, StatBand } from './Hero'
import { StatsPanel } from './StatsPanel'

/** `/info`: what is indexed, how a query moves, and the measured numbers. */
export function InfoPage() {
  return (
    <>
      <header className="info-hero">
        <div className="container info-hero__inner">
          <p className="mono-label info-hero__kicker">TRIALSCOPE / INFO</p>
          <h1 className="info-hero__title">Data and statistics</h1>
          <p className="info-hero__lede">
            What the index holds, how a query moves through the pipeline, and
            the measured latency and aggregate search demand behind the search
            page.
          </p>
          <p className="info-hero__links">
            Read the <a href={routeHref('about')}>methodology</a>, or browse
            the <a href={routeHref('glossary')}>glossary</a> of trial and
            health terms.
          </p>
        </div>
      </header>

      <PipelineSection />
      <StatBand />

      <div className="container page-content">
        <StatsPanel />
      </div>
    </>
  )
}
