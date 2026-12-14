import { useCallback, useEffect, useRef, useState } from 'react'
import { AboutPage } from './components/AboutPage'
import { GlossaryPage } from './components/GlossaryPage'
import { InfoPage } from './components/InfoPage'
import { MatchPage } from './components/MatchPage'
import { SafetyBanner } from './components/SafetyBanner'
import { SearchPage } from './components/SearchPage'
import { ThemeToggle } from './components/ThemeToggle'
import { TrialDetail } from './components/TrialDetail'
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
import './App.css'

/** Scrolls the document to the top without a smooth-scroll animation. */
function scrollToTop(): void {
  document.documentElement.scrollTop = 0
  document.body.scrollTop = 0
}

export default function App() {
  const route = useRoute()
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
            the header and footer outside it never animate. */}
        <div className="route-frame" key={route}>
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
        <TrialDetail nctId={selectedTrial} onClose={closeTrial} />
      )}
    </div>
  )
}
