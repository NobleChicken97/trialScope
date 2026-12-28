/**
 * Hydration-safe snapshots of page state carried in the URL fragment.
 *
 * Search and match state live in the fragment (`#q=...`, `#p=...`). The
 * prerendered shells are written with an empty hash (`entry-server.tsx`), so
 * a visit whose URL carries state must still render the shell's empty tree
 * while React hydrates, then switch to the state the fragment describes.
 * These hooks expose that two-step snapshot through `useSyncExternalStore`:
 * the server snapshot is the fixed prerender default (`client: false`), and
 * the client snapshot is parsed from `window.location.hash` (`client: true`).
 *
 * The client snapshot is cached so `getSnapshot` returns the same object
 * until the URL changes (React requires cached snapshots), and the cache is
 * refreshed on `hashchange` rather than read from `location.hash` every
 * render. That keeps the pages' own `replaceState` URL writes from feeding
 * back into their form state.
 */
import { useSyncExternalStore } from 'react'
import {
  hashParams,
  matchStateFromParams,
  matchStateToParams,
  searchStateFromParams,
  searchStateToParams,
} from './urlstate'
import type { MatchUrlState, SearchUrlState } from './urlstate'

/** A fragment snapshot, with the fixed prerender value flagged as server. */
export interface FragmentSnapshot<T> {
  /** Parsed page state, or the prerender default while `client` is false. */
  state: T
  /** False only for the hydration render's fixed prerender snapshot. */
  client: boolean
}

const EMPTY_SEARCH_STATE: SearchUrlState = searchStateFromParams(
  new URLSearchParams(),
)
const EMPTY_MATCH_STATE: MatchUrlState = matchStateFromParams(
  new URLSearchParams(),
)

function createFragmentStore<T>(
  parse: (hash: string) => T,
  serialize: (state: T) => string,
  empty: T,
) {
  const serverSnapshot: FragmentSnapshot<T> = { state: empty, client: false }
  let snapshot: FragmentSnapshot<T> | null = null
  let subscribers = 0

  function read(): FragmentSnapshot<T> {
    if (snapshot !== null) return snapshot
    const state = parse(window.location.hash)
    snapshot = {
      state: serialize(state) === '' ? empty : state,
      client: true,
    }
    return snapshot
  }

  function refresh(): void {
    const hash = window.location.hash
    const state = parse(hash)
    const key = serialize(state)
    // A non-empty hash that parses to no page state is an in-page anchor
    // (`#main`, `#term`) or another non-state hash, not a navigation to the
    // empty state; keep the state already shown. A real navigation to the
    // empty state arrives as `''` or `'#'` and clears it below.
    if (key === '' && hash !== '' && hash !== '#' && snapshot !== null) {
      return
    }
    // A fresh object on every external URL change, even when the parsed state
    // is equivalent, so subscribers observe the event and compare it with
    // the state they already show.
    snapshot = {
      state: key === '' ? empty : state,
      client: true,
    }
  }

  function subscribe(onStoreChange: () => void): () => void {
    function handleHashChange(): void {
      refresh()
      onStoreChange()
    }
    window.addEventListener('hashchange', handleHashChange)
    subscribers += 1
    return () => {
      window.removeEventListener('hashchange', handleHashChange)
      subscribers -= 1
      if (subscribers === 0) snapshot = null
    }
  }

  function getSnapshot(): FragmentSnapshot<T> {
    return read()
  }

  function getServerSnapshot(): FragmentSnapshot<T> {
    return serverSnapshot
  }

  return { subscribe, getSnapshot, getServerSnapshot }
}

const searchStore = createFragmentStore<SearchUrlState>(
  (hash) => searchStateFromParams(hashParams(hash)),
  (state) => searchStateToParams(state).toString(),
  EMPTY_SEARCH_STATE,
)
const matchStore = createFragmentStore<MatchUrlState>(
  (hash) => matchStateFromParams(hashParams(hash)),
  (state) => matchStateToParams(state).toString(),
  EMPTY_MATCH_STATE,
)

/** Current search fragment state, safe to hydrate. */
export function useSearchFragmentState(): FragmentSnapshot<SearchUrlState> {
  return useSyncExternalStore(
    searchStore.subscribe,
    searchStore.getSnapshot,
    searchStore.getServerSnapshot,
  )
}

/** Current match fragment state, safe to hydrate. */
export function useMatchFragmentState(): FragmentSnapshot<MatchUrlState> {
  return useSyncExternalStore(
    matchStore.subscribe,
    matchStore.getSnapshot,
    matchStore.getServerSnapshot,
  )
}
