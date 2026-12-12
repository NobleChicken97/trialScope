/** The two themes the design system ships. Dark is the TrialScope default. */
export type Theme = 'dark' | 'light'

export const THEME_STORAGE_KEY = 'trialscope-theme'

/** Browser-chrome colour of each theme, matching tokens.css surfaces. */
export const THEME_COLORS: Record<Theme, string> = {
  dark: '#0a0a0c',
  light: '#f4f1e9',
}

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

/**
 * Point the browser chrome at the chosen palette.
 *
 * `index.html` ships two OS-driven `theme-color` tags so a no-JS first visit
 * already matches the system preference. Once the app knows the resolved
 * theme (saved choice or OS), the first tag is kept without a media query
 * and the others are dropped: one active colour, matching the visible theme
 * even when it differs from the OS preference.
 */
export function applyThemeColor(theme: Theme): void {
  if (typeof document === 'undefined') return
  const metas = Array.from(
    document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]'),
  )
  if (metas.length === 0) {
    const meta = document.createElement('meta')
    meta.name = 'theme-color'
    meta.content = THEME_COLORS[theme]
    document.head.append(meta)
    return
  }
  const [active, ...rest] = metas
  rest.forEach((meta) => meta.remove())
  active.removeAttribute('media')
  active.setAttribute('content', THEME_COLORS[theme])
}

/** Apply the theme to the document so tokens.css can switch palettes. */
export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme
  document.documentElement.style.colorScheme = theme
  applyThemeColor(theme)
}
