/**
 * Local-only saved searches: search state kept in this browser, on this
 * device.
 *
 * Privacy boundary: an entry carries only the serialized search state
 * (`searchStateToParams` output — query, filters, options and compare ids).
 * Match profiles, medications and free-text notes are a different page's
 * state (`SearchUrlState` has nowhere to put them), so they can never be
 * stored here. Nothing leaves the browser; there is no server copy.
 *
 * Storage is never trusted: every read re-validates each entry and
 * round-trips its `params` through the URL-state parsers, so unknown keys,
 * out-of-range values and over-long compare lists are normalized away (or
 * the entry dropped) exactly as a hand-edited share link would be.
 */
import { useSyncExternalStore } from 'react'
import type { SearchUrlState } from './urlstate'
import { searchStateFromParams, searchStateToParams } from './urlstate'

/** Local storage key of the saved-search list. */
export const SAVED_SEARCHES_KEY = 'trialscope-saved-searches'

/** Most saved searches kept on the device; older ones fall off the end. */
export const MAX_SAVED_SEARCHES = 20

/** One saved search: a named snapshot of serialized search state. */
export interface SavedSearch {
  /** Stable id within the list, used for delete. */
  id: string
  /** Display name, derived from the query text at save time. */
  name: string
  /** `searchStateToParams(state).toString()`; defaults already omitted. */
  params: string
  /** When the search was saved (or last re-saved), epoch milliseconds. */
  savedAt: number
}

/** The fixed empty list every prerendered shell is rendered with. */
const EMPTY_SAVED_SEARCHES: readonly SavedSearch[] = Object.freeze([])

/** In-session list. `null` means "not loaded from storage yet". */
let cachedSavedSearches: readonly SavedSearch[] | null = null

const listeners = new Set<() => void>()

function notifySavedSearches(): void {
  listeners.forEach((listener) => listener())
}

/** True for a plain JSON object. */
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

/**
 * One stored entry, re-validated and round-trip normalized, or `null` when
 * it cannot be trusted: string id/name/params are required, and the entry
 * must survive a parse/serialize round-trip with something left in it.
 */
function normalizeSavedSearch(value: unknown): SavedSearch | null {
  if (!isRecord(value)) return null
  const { id, name, params, savedAt } = value
  if (typeof id !== 'string' || id.trim() === '') return null
  if (typeof name !== 'string' || name.trim() === '') return null
  if (typeof params !== 'string') return null
  let normalizedParams: string
  try {
    normalizedParams = searchStateToParams(
      searchStateFromParams(new URLSearchParams(params)),
    ).toString()
  } catch {
    return null
  }
  if (normalizedParams === '') return null
  return {
    id,
    name: name.trim(),
    params: normalizedParams,
    savedAt:
      typeof savedAt === 'number' && Number.isFinite(savedAt) ? savedAt : 0,
  }
}

/**
 * A stored list, normalized entry by entry: unreadable entries dropped,
 * duplicate ids/params collapsed (first, i.e. newest, wins), newest first,
 * capped at `MAX_SAVED_SEARCHES`.
 */
function normalizeSavedSearches(values: unknown[]): SavedSearch[] {
  const seenIds = new Set<string>()
  const seenParams = new Set<string>()
  const normalized: SavedSearch[] = []
  for (const value of values) {
    const entry = normalizeSavedSearch(value)
    if (entry === null || seenIds.has(entry.id) || seenParams.has(entry.params)) {
      continue
    }
    seenIds.add(entry.id)
    seenParams.add(entry.params)
    normalized.push(entry)
    if (normalized.length >= MAX_SAVED_SEARCHES) break
  }
  return normalized
}

/**
 * The stored list, freshly normalized. `null` when storage cannot be read
 * at all (blocked/private mode), so callers can keep the in-session list
 * instead of mistaking a refused read for an empty list.
 */
function readSavedSearchesFromStorage(): SavedSearch[] | null {
  try {
    const raw = window.localStorage.getItem(SAVED_SEARCHES_KEY)
    if (raw === null) return []
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return normalizeSavedSearches(parsed)
  } catch {
    return null
  }
}

function sameSavedSearches(
  a: readonly SavedSearch[],
  b: readonly SavedSearch[],
): boolean {
  return (
    a.length === b.length &&
    a.every(
      (entry, index) =>
        entry.id === b[index].id &&
        entry.name === b[index].name &&
        entry.params === b[index].params &&
        entry.savedAt === b[index].savedAt,
    )
  )
}

/**
 * Reads the saved list from storage, normalized. Corrupt or unreadable
 * storage yields the in-session list when there is one, else an empty list;
 * this never throws. A successful read refreshes the in-session snapshot
 * the hook serves, so entries seeded before a page loads are picked up.
 */
export function readSavedSearches(): readonly SavedSearch[] {
  const fresh = readSavedSearchesFromStorage()
  if (fresh === null) return cachedSavedSearches ?? EMPTY_SAVED_SEARCHES
  if (
    cachedSavedSearches === null ||
    !sameSavedSearches(cachedSavedSearches, fresh)
  ) {
    cachedSavedSearches = fresh
    notifySavedSearches()
  }
  return cachedSavedSearches
}

/** The in-session list, loading it from storage on first use. */
function currentSavedSearches(): readonly SavedSearch[] {
  if (cachedSavedSearches !== null) return cachedSavedSearches
  cachedSavedSearches = readSavedSearchesFromStorage() ?? EMPTY_SAVED_SEARCHES
  return cachedSavedSearches
}

/** Persists the list, ignoring storage that refuses writes. */
function persistSavedSearches(entries: readonly SavedSearch[]): void {
  try {
    window.localStorage.setItem(SAVED_SEARCHES_KEY, JSON.stringify(entries))
  } catch {
    // The in-session list already updated; only persistence across visits
    // is lost when storage refuses the write.
  }
}

/** Replaces the in-session list, persists it best-effort, and notifies. */
function replaceSavedSearches(entries: readonly SavedSearch[]): void {
  cachedSavedSearches = entries
  persistSavedSearches(entries)
  notifySavedSearches()
}

/** A fresh entry id; storage-backed ids stay unique within the list. */
function createSavedSearchId(): string {
  const cryptoObject = globalThis.crypto
  if (
    cryptoObject !== undefined &&
    typeof cryptoObject.randomUUID === 'function'
  ) {
    return cryptoObject.randomUUID()
  }
  return `${Date.now()}-${Math.random().toString(36).slice(2)}`
}

/** Display name for a new entry: the query text, capped, or a fallback. */
function savedSearchName(query: string): string {
  const name = query.trim().slice(0, 48)
  return name === '' ? 'Search' : name
}

/**
 * Saves a search state on this device, newest first.
 *
 * Re-saving a state that is already stored (same serialized params) moves
 * the existing entry to the front and refreshes its `savedAt` instead of
 * duplicating it. Beyond `MAX_SAVED_SEARCHES` the oldest entries fall off.
 * Returns the stored entry, or `null` for an empty state that serializes
 * to nothing. The in-session list updates even when storage refuses the
 * write.
 */
export function saveSavedSearch(state: SearchUrlState): SavedSearch | null {
  const params = searchStateToParams(state).toString()
  if (params === '') return null
  const current = currentSavedSearches()
  const savedAt = Date.now()
  const existing = current.find((entry) => entry.params === params)
  if (existing !== undefined) {
    const refreshed: SavedSearch = { ...existing, savedAt }
    replaceSavedSearches(
      [refreshed, ...current.filter((entry) => entry.params !== params)].slice(
        0,
        MAX_SAVED_SEARCHES,
      ),
    )
    return refreshed
  }
  const entry: SavedSearch = {
    id: createSavedSearchId(),
    name: savedSearchName(state.query),
    params,
    savedAt,
  }
  replaceSavedSearches([entry, ...current].slice(0, MAX_SAVED_SEARCHES))
  return entry
}

/** Removes one saved search by id. Unknown ids leave the list unchanged. */
export function deleteSavedSearch(id: string): void {
  replaceSavedSearches(
    currentSavedSearches().filter((entry) => entry.id !== id),
  )
}

/** Removes every saved search from this device. */
export function clearSavedSearches(): void {
  replaceSavedSearches([])
}

/** The search state a saved entry restores, parsed defensively. */
export function stateFromSavedSearch(entry: SavedSearch): SearchUrlState {
  return searchStateFromParams(new URLSearchParams(entry.params))
}

function subscribeToSavedSearches(onStoreChange: () => void): () => void {
  listeners.add(onStoreChange)
  return () => {
    listeners.delete(onStoreChange)
    // Like the fragment stores: with no subscriber left, the next mount
    // re-reads storage instead of serving a snapshot loaded before it.
    if (listeners.size === 0) cachedSavedSearches = null
  }
}

function getSavedSearchesSnapshot(): readonly SavedSearch[] {
  return currentSavedSearches()
}

function getServerSavedSearchesSnapshot(): readonly SavedSearch[] {
  return EMPTY_SAVED_SEARCHES
}

/**
 * Saved searches, safe to hydrate.
 *
 * Prerendered shells show the fixed empty server snapshot (`Saved searches
 * (0)`), so the server markup always adopts; after hydration the hook
 * serves the device's real list and re-renders on every save/delete/clear.
 * The snapshot identity is stable until a mutator (or a fresh storage
 * read that disagrees) replaces it.
 */
export function useSavedSearches(): readonly SavedSearch[] {
  return useSyncExternalStore(
    subscribeToSavedSearches,
    getSavedSearchesSnapshot,
    getServerSavedSearchesSnapshot,
  )
}
