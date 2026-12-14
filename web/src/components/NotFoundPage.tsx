/**
 * The view for a path the app does not serve.
 *
 * The hosting answers every path with the app shell and a 200, so the router
 * falls back to the search route for anything it does not recognise; without
 * this view a mistyped address silently showed the search page. It reuses the
 * no-results block's classes (`results-empty`, `hint`, `search-empty__links`)
 * so no new stylesheet rule is needed and the page reads like the rest of the
 * site. `meta.ts` gives the same path a `noindex` head.
 */
import { routeHref } from '../lib/router'

interface NotFoundPageProps {
  /** The path that does not resolve to a page, as typed. */
  path: string
}

/** `/nope`: says what happened and puts the search one click away. */
export function NotFoundPage({ path }: NotFoundPageProps) {
  return (
    <div className="container page-content">
      <section
        className="results-empty"
        aria-labelledby="not-found-title"
        data-reveal=""
      >
        <p className="mono-label results-empty__label">404 / Not found</p>
        <h1 className="results-empty__title" id="not-found-title">
          Page not found
        </h1>
        <p className="hint">
          There is no page at <code>{path}</code>. Trial search itself is
          unaffected.
        </p>
        <p className="search-empty__links">
          <a href={routeHref('search')}>Search clinical trials</a>, check a
          profile with <a href={routeHref('match')}>the eligibility matcher</a>,
          or read <a href={routeHref('about')}>how TrialScope works</a>.
        </p>
      </section>
    </div>
  )
}
