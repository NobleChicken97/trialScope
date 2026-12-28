import { useCallback } from 'react'
import { useTheme } from '../lib/theme'
import type { Theme } from '../lib/theme'

/**
 * Quiet header control that flips the palette.
 *
 * The visible label names the theme the button switches to ("Light" while
 * dark), while the accessible name spells the action out. The choice is
 * persisted only when the user makes it, so a first visit keeps following
 * the OS preference until it is overridden. `useTheme` renders the fixed dark
 * palette during hydration (matching the shell) and the resolved palette
 * after it.
 */
export function ThemeToggle() {
  const [theme, chooseTheme] = useTheme()

  const chooseNext = useCallback(() => {
    const next: Theme = theme === 'dark' ? 'light' : 'dark'
    chooseTheme(next)
  }, [theme, chooseTheme])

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
