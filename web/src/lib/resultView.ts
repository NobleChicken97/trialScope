import { useCallback, useState, useSyncExternalStore } from 'react'

/** Result layouts the search page can show. */
export type ResultView = 'brief' | 'compact'

/** Local storage key of the chosen result layout. */
export const RESULT_VIEW_KEY = 'trialscope-result-view'

/** The fixed layout every prerendered shell is rendered with. */
const SERVER_RESULT_VIEW: ResultView = 'brief'

/** The view toggle is the only writer while the page runs. */
const subscribeToResultView = () => () => {}

/** Reads the saved layout; storage may be unavailable (private mode). */
export function readResultView(): ResultView {
  try {
    return window.localStorage.getItem(RESULT_VIEW_KEY) === 'compact'
      ? 'compact'
      : 'brief'
  } catch {
    return 'brief'
  }
}

/** Saves the chosen layout, ignoring storage that refuses writes. */
export function writeResultView(view: ResultView): void {
  try {
    window.localStorage.setItem(RESULT_VIEW_KEY, view)
  } catch {
    // The page still switches; only the memory of the choice is lost.
  }
}

function getServerResultView(): ResultView {
  return SERVER_RESULT_VIEW
}

/**
 * Saved result layout, safe to hydrate.
 *
 * The shells are rendered with the default brief layout (`entry-server.tsx`),
 * so the hydration render uses that fixed server snapshot and matches the
 * shell. Once hydrated, `useSyncExternalStore` reads the saved layout and
 * re-renders the toggle when the visitor chose compact, so a saved layout no
 * longer forces a fresh render.
 */
export function useResultView(): readonly [ResultView, (next: ResultView) => void] {
  const stored = useSyncExternalStore(
    subscribeToResultView,
    readResultView,
    getServerResultView,
  )
  const [chosen, setChosen] = useState<ResultView | null>(null)
  const chooseView = useCallback((next: ResultView) => {
    setChosen(next)
    writeResultView(next)
  }, [])
  return [chosen ?? stored, chooseView] as const
}
