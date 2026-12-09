/** The two themes the design system ships. Dark is the TrialScope default. */
export type Theme = 'dark' | 'light'

export const THEME_STORAGE_KEY = 'trialscope-theme'

/**
 * Resolve the theme before the first render.
 *
 * Order: an explicit saved choice wins; otherwise honour the operating
 * system; otherwise fall back to dark. localStorage and matchMedia are
 * guarded because tests (jsdom) and hardened browsers may not provide them.
 */
export function getInitialTheme(): Theme {
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY)
    if (stored === 'light' || stored === 'dark') return stored
  } catch {
    /* Storage can be blocked; fall through to the system preference. */
  }
  if (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-color-scheme: light)').matches
  ) {
    return 'light'
  }
  return 'dark'
}

/** Apply the theme to the document so tokens.css can switch palettes. */
export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme
  document.documentElement.style.colorScheme = theme
}
