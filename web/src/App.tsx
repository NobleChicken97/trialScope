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

      <header className="app-header">
        <div className="brand-block">
          <p className="brand">TrialScope</p>
          <p className="tagline">Search clinical trials from the public registry</p>
        </div>
        <div className="header-actions">
          <nav className="app-nav" aria-label="Main">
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
          <ThemeToggle />
        </div>
      </header>

      <SafetyBanner />

      <main id="main" tabIndex={-1}>
        {route === 'search' && <SearchPage onOpenTrial={openTrial} />}
        {route === 'match' && <MatchPage />}
        {route === 'about' && <AboutPage />}
      </main>

      <footer className="app-footer">
        <p>
          Data from ClinicalTrials.gov. TrialScope is an independent project,
          not affiliated with any company or sponsor.
        </p>
        <p>
          Informational and educational project. Not a medical device and not
          medical advice.
        </p>
      </footer>

      {selectedTrial && (
        <TrialDetail nctId={selectedTrial} onClose={closeTrial} />
      )}
    </div>
  )
}
