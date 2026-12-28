import { useCallback, useSyncExternalStore } from 'react'

/**
 * Media query result, safe to hydrate.
 *
 * The static renderer's `matchMedia` never matches (`entry-server.tsx`), so
 * the hydration render uses `false` - the fixed prerender snapshot the shell
 * was rendered with - and only after hydration reads the browser's answer.
 * `fallback` is the answer where the browser has no `matchMedia` (jsdom and
 * some hardened environments).
 */
export function useMediaQuery(query: string, fallback: boolean): boolean {
  const subscribe = useCallback(
    (onStoreChange: () => void) => {
      if (typeof window.matchMedia !== 'function') return () => {}
      const media = window.matchMedia(query)
      if (typeof media.addEventListener !== 'function') return () => {}
      media.addEventListener('change', onStoreChange)
      return () => media.removeEventListener('change', onStoreChange)
    },
    [query],
  )
  const getSnapshot = useCallback(() => {
    if (typeof window.matchMedia !== 'function') return fallback
    return window.matchMedia(query).matches
  }, [query, fallback])
  const getServerSnapshot = useCallback(() => false, [])
  return useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot)
}
