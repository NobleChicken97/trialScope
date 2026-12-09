import { useCallback, useEffect, useState } from 'react'
import {
  THEME_STORAGE_KEY,
  applyTheme,
  getInitialTheme,
  type Theme,
} from '../lib/theme'

/**
 * Quiet header control that flips the palette.
 *
 * The visible label names the theme the button switches to ("Light" while
 * dark), while the accessible name spells the action out. The choice is
 * persisted only when the user makes it, so a first visit keeps following
 * the OS preference until it is overridden.
 */
export function ThemeToggle() {
  const [theme, setTheme] = useState<Theme>(getInitialTheme)

  useEffect(() => {
    applyTheme(theme)
  }, [theme])

  const chooseNext = useCallback(() => {
    const next: Theme = theme === 'dark' ? 'light' : 'dark'
    setTheme(next)
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, next)
    } catch {
      /* Persistence is a convenience; the toggle still works without it. */
    }
  }, [theme])

  const next: Theme = theme === 'dark' ? 'light' : 'dark'

  return (
    <button
      type="button"
      className="theme-toggle"
      onClick={chooseNext}
      aria-label={`Switch to ${next} theme`}
    >
      {next === 'light' ? 'Light' : 'Dark'}
    </button>
  )
}
