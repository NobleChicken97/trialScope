import {
  Component,
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import type { ComponentType, ReactNode } from 'react'
import { SafetyBanner } from './components/SafetyBanner'
import { SearchPage } from './components/SearchPage'
import { ThemeToggle } from './components/ThemeToggle'
import { usePageMeta } from './lib/meta'
import { useReveal } from './lib/reveal'
import {
  ROUTES,
  ROUTE_LABELS,
  navigate,
  routeFromPath,
  routeHref,
  useRoute,
} from './lib/router'
import type { Route } from './lib/router'
import './App.css'

/**
 * Pages mounted by route.
 *
 * Only the search page is needed for the first paint, so it stays in the
 * initial chunk; the matcher, the long-read pages and the glossary are split
 * into their own chunks and resolved on demand. The trial sheet and its
 * reference panel are split the same way: they only exist after a click.
 *
 * The static build (`entry-server.tsx`) renders every page, so it resolves
 * them synchronously and passes them in `AppProps.pages`; the client entry
 * resolves the current route's chunk the same way before it hydrates, so a
 * prerendered page is never replaced by a loading fallback.
 */
export interface AppPages {
  MatchPage: ComponentType<{ onOpenTrial: (nctId: string) => void }>
  AboutPage: ComponentType
  InfoPage: ComponentType
  GlossaryPage: ComponentType
}

/**
 * Dynamic import of each split page.
 *
 * These specifiers are the ones `src/main.tsx` pre-resolves before hydrating
 * (`ROUTE_PAGE_IMPORTS`) and the ones `entry-server.tsx` imports statically;
 * all three name the same modules, so Vite emits one chunk per page.
 */
const loadMatchPage = () =>
  import('./components/MatchPage').then((module) => module.MatchPage)
const loadAboutPage = () =>
  import('./components/AboutPage').then((module) => module.AboutPage)
const loadInfoPage = () =>
  import('./components/InfoPage').then((module) => module.InfoPage)
const loadGlossaryPage = () =>
  import('./components/GlossaryPage').then((module) => module.GlossaryPage)
const loadTrialDetail = () =>
  import('./components/TrialDetail').then((module) => module.TrialDetail)

const LAZY_PAGES: AppPages = {
  MatchPage: lazy(async () => ({ default: await loadMatchPage() })),
  AboutPage: lazy(async () => ({ default: await loadAboutPage() })),
  InfoPage: lazy(async () => ({ default: await loadInfoPage() })),
  GlossaryPage: lazy(async () => ({ default: await loadGlossaryPage() })),
}

const TrialDetail = lazy(async () => ({ default: await loadTrialDetail() }))

/** Page component that renders each split route. */
const ROUTE_PAGE_KEYS: Record<Exclude<Route, 'search'>, keyof AppPages> = {
  match: 'MatchPage',
  about: 'AboutPage',
  info: 'InfoPage',
  glossary: 'GlossaryPage',
}

/**
 * Stand-in while a split route's chunk is in flight.
 *
 * The prerendered shells and a hydrated page never show it: the client entry
 * resolves the route's chunk before it hydrates, and the static build renders
 * the pages directly. It is only seen when an in-app navigation reaches a
 * page whose chunk has not been fetched yet.
 */
function RouteFallback() {
  return (
    <div className="container page-content">
      <p role="status" className="hint">
        Loading page…
      </p>
    </div>
  )
}

/**
 * Stand-in while the trial sheet's chunk is in flight: the same backdrop and
 * sheet frame, so opening a trial does not jump the page it covers.
 */
function TrialSheetFallback() {
  return (
    <div className="modal-backdrop">
      <div className="modal trial-sheet" aria-busy="true">
        <p role="status" className="modal-status">
          Opening trial details…
        </p>
      </div>
    </div>
  )
}

/**
 * Catches a split page (or trial sheet) whose chunk failed to load - offline,
 * or a deploy replaced the hashed files - so one failed navigation cannot
 * blank the app. The link is a full page load, which fetches the current
 * build's chunks. It renders its children untouched while nothing has failed,
 * so it adds no element to the hydrated tree.
 */
class ChunkErrorBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false }

  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true }
  }

  render() {
    if (!this.state.failed) return this.props.children
    return (
      <div className="container page-content">
        <p role="alert" className="error">
          This part of the page could not be loaded.{' '}
          <a href={routeHref('search')}>Reload TrialScope</a> to try again.
        </p>
      </div>
    )
  }
}

/** Props of the app shell. */
export interface AppProps {
  /**
   * Resolved page components, merged over the lazy defaults. The static build
   * passes all of them; the client entry passes only the current route's page.
   */
  pages?: Partial<AppPages>
}

/** Scrolls the document to the top without a smooth-scroll animation. */
function scrollToTop(): void {
  document.documentElement.scrollTop = 0
  document.body.scrollTop = 0
}

export default function App({ pages }: AppProps = {}) {
  const resolved = useMemo<AppPages>(
    () => ({ ...LAZY_PAGES, ...pages }),
    [pages],
  )
  const { MatchPage, AboutPage, InfoPage, GlossaryPage } = resolved
  const route = useRoute()
  const pageKey = route === 'search' ? undefined : ROUTE_PAGE_KEYS[route]
  /**
   * True when the page for this route is already resolved, so rendering it
   * cannot suspend: the search page is always in the initial chunk, and the
   * split pages are preloaded by the client entry before it hydrates or by
   * the static build.
   */
  const pageResolved = pageKey === undefined || pages?.[pageKey] !== undefined
  const [selectedTrial, setSelectedTrial] = useState<string | null>(null)
  const previousRoute = useRef(route)

  // The tab title, description and canonical URL follow the route.
  usePageMeta(route)

  // A client-side route change must announce the new page, not leave focus on
  // the nav link that was pressed. Move it to the new h1 (a landmark fallback),
  // never let it fall to <body>. The ref keeps the first render from stealing
  // focus on load.
  useEffect(() => {
    if (previousRoute.current === route) return
    previousRoute.current = route
    const heading = document.querySelector<HTMLElement>('main h1')
    if (heading) {
      heading.tabIndex = -1
      heading.focus({ preventScroll: true })
    } else {
      document.getElementById('main')?.focus({ preventScroll: true })
    }
  }, [route])

  // One observation pass per route and per trial sheet, so a scroll-reveal
  // element that mounts later (the sheet's criteria drawing) is picked up.
  useReveal([route, selectedTrial])

  const openTrial = useCallback((nctId: string) => setSelectedTrial(nctId), [])
  const closeTrial = useCallback(() => setSelectedTrial(null), [])

  // One delegated handler keeps every same-origin route anchor a real link
  // (href, middle-click, keyboard) while navigating without a page load.
  useEffect(() => {
    function handleClick(event: MouseEvent) {
      if (event.defaultPrevented || event.button !== 0) return
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
        return
      }
      const target = event.target
      if (!(target instanceof Element)) return
      const anchor = target.closest('a')
      if (!(anchor instanceof HTMLAnchorElement)) return
      if (anchor.target !== '' && anchor.target !== '_self') return
      if (anchor.hasAttribute('download')) return
      const href = anchor.getAttribute('href')
      if (href === null || !href.startsWith('/') || href.startsWith('//')) {
        return
      }
      if (anchor.origin !== window.location.origin) return

      event.preventDefault()
      const next = new URL(anchor.href)
      // Re-clicking the current page must not stack duplicate history
      // entries or drop the state fragment the page is showing.
      const samePage =
        next.search === '' &&
        next.hash === '' &&
        routeFromPath(next.pathname) === routeFromPath(window.location.pathname)
      if (samePage) {
        scrollToTop()
        return
      }
      navigate(`${next.pathname}${next.search}${next.hash}`)
      scrollToTop()
    }

    document.addEventListener('click', handleClick)
    return () => document.removeEventListener('click', handleClick)
  }, [])

  /**
   * The page for the current route. Built before the shell markup so the
   * boundary below can wrap it without changing the rendered tree: a Suspense
   * boundary adds no element of its own.
   */
  const routeContent = (
    <>
      {route === 'search' && <SearchPage onOpenTrial={openTrial} />}
      {route === 'match' && (
        <div className="container page-content">
          <MatchPage onOpenTrial={openTrial} />
        </div>
      )}
      {route === 'about' && (
        <div className="container page-content">
          <AboutPage />
        </div>
      )}
      {route === 'info' && <InfoPage />}
      {route === 'glossary' && (
        <div className="container page-content">
          <GlossaryPage />
        </div>
      )}
    </>
  )

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main">
        Skip to main content
      </a>

      <header className="site-header">
        <div className="container site-header__inner">
          <a className="wordmark" href={routeHref('search')}>
            TrialScope
          </a>
          <nav className="site-nav" aria-label="Main">
            {ROUTES.map((item) => (
              <a
                key={item}
                href={routeHref(item)}
                className="nav-link"
                aria-current={route === item ? 'page' : undefined}
              >
                {ROUTE_LABELS[item]}
              </a>
            ))}
          </nav>
          <div className="site-header__actions">
            <ThemeToggle />
            <a className="cta-pill" href={routeHref('search')}>
              Search trials
              <span className="cta-arrow" aria-hidden="true">
                →
              </span>
            </a>
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1}>
        {/* The safety statement is page content, not chrome: it lives inside
            main so it sits in a landmark (axe `region`), stays reachable by
            the skip link, and is hidden with the rest of main when a trial
            sheet is printed. */}
        <div className="container">
          <SafetyBanner />
        </div>
        {/* Keyed by route: a navigation replays the 180ms page entrance, and
            the header and footer outside it never animate. The boundary
            covers the split pages: only an in-app navigation to a chunk that
            has not been fetched yet can suspend here. */}
        <div className="route-frame" key={route}>
          {/* A boundary exists only for a page whose chunk is not in hand. A
              resolved page renders without one: a Suspense boundary hydrates
              its children in a second pass, and the scroll-reveal classes the
              app adds after the first commit would then disagree with the
              markup React compares in that pass. */}
          {pageResolved ? (
            <ChunkErrorBoundary>{routeContent}</ChunkErrorBoundary>
          ) : (
            <ChunkErrorBoundary>
              <Suspense fallback={<RouteFallback />}>{routeContent}</Suspense>
            </ChunkErrorBoundary>
          )}
        </div>
      </main>

      <footer className="site-footer">
        <div className="container site-footer__inner">
          <p className="mono-label site-footer__colophon">
            TrialScope / ClinicalTrials.gov
          </p>
          <p>
            Data from ClinicalTrials.gov. TrialScope is an independent project,
            not affiliated with any company or sponsor.
          </p>
          <p>
            Informational and educational project. Not a medical device and not
            medical advice.
          </p>
          <p className="site-footer__links">
            <a href={routeHref('glossary')}>Reference glossary</a>
          </p>
        </div>
      </footer>

      {selectedTrial && (
        <ChunkErrorBoundary>
          <Suspense fallback={<TrialSheetFallback />}>
            <TrialDetail nctId={selectedTrial} onClose={closeTrial} />
          </Suspense>
        </ChunkErrorBoundary>
      )}
    </div>
  )
}
