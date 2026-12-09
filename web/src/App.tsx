import { useCallback, useState } from 'react'
import { AboutPage } from './components/AboutPage'
import { MatchPage } from './components/MatchPage'
import { SafetyBanner } from './components/SafetyBanner'
import { SearchPage } from './components/SearchPage'
import { ThemeToggle } from './components/ThemeToggle'
import { TrialDetail } from './components/TrialDetail'
import { ROUTES, ROUTE_LABELS, routeHref, useRoute } from './lib/router'
import './App.css'

export default function App() {
  const route = useRoute()
  const [selectedTrial, setSelectedTrial] = useState<string | null>(null)

  const openTrial = useCallback((nctId: string) => setSelectedTrial(nctId), [])
  const closeTrial = useCallback(() => setSelectedTrial(null), [])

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
        {route === 'search' && <SearchPage onOpenTrial={openTrial} />}
        {route === 'match' && (
          <div className="container page-content">
            <MatchPage />
          </div>
        )}
        {route === 'about' && (
          <div className="container page-content">
            <AboutPage />
          </div>
        )}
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
        </div>
      </footer>

      {selectedTrial && (
        <TrialDetail nctId={selectedTrial} onClose={closeTrial} />
      )}
    </div>
  )
}
