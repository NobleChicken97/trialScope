/**
 * One-shot scroll reveal.
 *
 * Elements marked `data-reveal` gain `is-inview` when they first intersect
 * the viewport; the stylesheet owns the transition and gates it behind
 * `prefers-reduced-motion: no-preference`. Nothing may be hidden without
 * JavaScript: the hidden state only applies under `html.reveal-ready`, a
 * class this module adds once it is actually observing. When
 * `IntersectionObserver` is unavailable (jsdom, older browsers) every marked
 * element is revealed immediately.
 *
 * `data-reveal=""` is a plain fade-rise for editorial blocks.
 * `data-reveal="draw"` is a schematic: the stylesheet draws its connectors
 * and fades its labels.
 * `data-reveal="rule"` is the stat band, whose rule sweeps in.
 */
import { useEffect } from 'react'

/** Attribute every observable element carries. */
export const REVEAL_SELECTOR = '[data-reveal]'

/** Class that marks an element as revealed. */
export const REVEAL_IN_VIEW = 'is-inview'

/** Class on `<html>` that arms the hidden state in the stylesheet. */
export const REVEAL_READY = 'reveal-ready'

/** Document that owns a root node. */
function documentOf(root: ParentNode): Document {
  const node = root as Node
  return node.nodeType === Node.DOCUMENT_NODE
    ? (root as Document)
    : node.ownerDocument ?? document
}

/** Reveals every marked element under `root` immediately. */
export function revealAll(root: ParentNode = document): void {
  root.querySelectorAll(REVEAL_SELECTOR).forEach((element) => {
    element.classList.add(REVEAL_IN_VIEW)
  })
}

/**
 * Observes every not-yet-revealed element under `root`.
 *
 * Returns a cleanup function that disconnects the observer; a route change
 * or a new trial sheet calls it and starts a fresh observation pass.
 */
export function observeReveals(root: ParentNode = document): () => void {
  const elements = Array.from(
    root.querySelectorAll(REVEAL_SELECTOR),
  ).filter((element) => !element.classList.contains(REVEAL_IN_VIEW))

  if (elements.length === 0) return () => {}

  if (typeof IntersectionObserver === 'undefined') {
    elements.forEach((element) => element.classList.add(REVEAL_IN_VIEW))
    return () => {}
  }

  // Plain editorial fades already on screen are marked before the hidden
  // state is armed, so a route change never fades out content the reader is
  // looking at. Schematics and the stat rule keep their one-shot entrance:
  // they hide only their own strokes/labels, never a whole readable block.
  const doc = documentOf(root)
  const viewportWidth = window.innerWidth || doc.documentElement.clientWidth
  const viewportHeight = window.innerHeight || doc.documentElement.clientHeight
  const pending = elements.filter((element) => {
    if (element.getAttribute('data-reveal') !== '') return true
    const rect = element.getBoundingClientRect()
    const onScreen =
      rect.bottom > 0 &&
      rect.top < viewportHeight * 0.94 &&
      rect.right > 0 &&
      rect.left < viewportWidth
    if (onScreen) element.classList.add(REVEAL_IN_VIEW)
    return !onScreen
  })

  if (pending.length === 0) return () => {}

  doc.documentElement.classList.add(REVEAL_READY)

  const observer = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (!entry.isIntersecting) return
        entry.target.classList.add(REVEAL_IN_VIEW)
        observer.unobserve(entry.target)
      })
    },
    // Slightly inside the viewport so an element animates as it is read,
    // not while it is still mostly below the fold.
    { threshold: 0.12, rootMargin: '0px 0px -6% 0px' },
  )

  pending.forEach((element) => observer.observe(element))
  return () => observer.disconnect()
}

/**
 * Reveals the current page after mount and again whenever `dependencies`
 * change (route change, trial sheet opening, trial data arriving).
 */
export function useReveal(dependencies: readonly unknown[] = []): void {
  useEffect(
    () => observeReveals(),
    // The caller owns the dependency list; it is the trigger for a fresh
    // observation pass, not a value the effect reads.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    dependencies,
  )
}
