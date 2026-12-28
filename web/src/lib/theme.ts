import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'

/** The two themes the design system ships. Dark is the TrialScope default. */
export type Theme = 'dark' | 'light'

export const THEME_STORAGE_KEY = 'trialscope-theme'

/** Media query of the operating system's light palette preference. */
const LIGHT_QUERY = '(prefers-color-scheme: light)'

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
    window.matchMedia(LIGHT_QUERY).matches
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

/** The fixed palette every prerendered shell is rendered with. */
const SERVER_THEME: Theme = 'dark'

/**
 * Follow the OS palette while no explicit choice is stored.
 *
 * `getInitialTheme` reads the saved choice first, so an OS change only moves
 * the snapshot when the visitor has not overridden the palette.
 */
function subscribeToTheme(onStoreChange: () => void): () => void {
  if (typeof window.matchMedia !== 'function') return () => {}
  const media = window.matchMedia(LIGHT_QUERY)
  if (typeof media.addEventListener !== 'function') return () => {}
  media.addEventListener('change', onStoreChange)
  return () => {
    if (typeof media.removeEventListener === 'function') {
      media.removeEventListener('change', onStoreChange)
    }
  }
}

function getServerTheme(): Theme {
  return SERVER_THEME
}

/**
 * Resolved palette, safe to hydrate.
 *
 * The prerendered shells are always dark (`entry-server.tsx`), so the
 * hydration render uses that fixed server snapshot and matches the shell.
 * Once hydrated, `useSyncExternalStore` reads the browser's resolved palette
 * (saved choice, then OS preference) and re-renders if it is light, so a
 * light-palette visit adopts the shell instead of forcing a fresh render.
 *
 * The returned setter records the visitor's choice and persists it as a
 * convenience; the choice still wins when storage refuses the write. The
 * effect applies the browser's live palette rather than the hydration
 * render's dark snapshot, so a light document never looks dark for a frame.
 */
export function useTheme(): readonly [Theme, (next: Theme) => void] {
  const resolved = useSyncExternalStore(
    subscribeToTheme,
    getInitialTheme,
    getServerTheme,
  )
  const [chosen, setChosen] = useState<Theme | null>(null)
  const theme = chosen ?? resolved

  useEffect(() => {
    applyTheme(chosen ?? getInitialTheme())
  }, [chosen, resolved])

  const chooseTheme = useCallback((next: Theme) => {
    setChosen(next)
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, next)
    } catch {
      /* Persistence is a convenience; the toggle still works without it. */
    }
  }, [])

  return [theme, chooseTheme] as const
}
