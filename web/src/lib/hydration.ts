/**
 * Whether the client may adopt a prerendered shell, or must render fresh.
 *
 * `scripts/prerender.mjs` writes real markup into `#root` for every route, so
 * the browser paints before the bundle runs. `src/main.tsx` then has two ways
 * to start React: `hydrateRoot` reuses that markup, `createRoot` replaces it.
 *
 * The shells are rendered in a fixed environment: dark palette, empty
 * fragment, collapsed filter rail, default result view (`entry-server.tsx`).
 * The client reproduces that same tree for its hydration render and adopts
 * the browser's real state after hydration (`useSyncExternalStore` server
 * snapshots in `lib/theme.ts`, `lib/resultView.ts`, `lib/mediaQuery.ts`,
 * `lib/fragmentState.ts` and `lib/router.ts`). A light palette, a shared
 * `/search#q=...` link or a saved compact layout therefore hydrates the shell
 * and updates in place instead of forcing a fresh render.
 *
 * Two cases still cannot adopt the shell:
 *
 * - no markup: the dev server, or a shell built without the prerender step.
 * - an unknown path: the `/404` shell is served for every unknown URL and
 *   names the path generically, while the app names the one that was typed.
 */
import { isKnownPath } from './meta'

/** The browser state the decision depends on, read by `main.tsx`. */
export interface ShellState {
  /** True when `#root` already holds prerendered children. */
  hasMarkup: boolean
  /** `window.location.pathname`. */
  pathname: string
}

/** True when the client should hydrate `#root` rather than render into it. */
export function shouldHydrate(state: ShellState): boolean {
  if (!state.hasMarkup) return false
  if (!isKnownPath(state.pathname)) return false
  return true
}
