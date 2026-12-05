import type { ReactNode } from 'react'

const MARK_TAG = /(<\/?mark>)/gi

/**
 * Renders a server-provided snippet as React nodes.
 *
 * The server is the only source of `<mark>` highlights. Everything else is
 * escaped: the raw string is never passed to `dangerouslySetInnerHTML`, and
 * the only element ever created is `<mark>`. A `<script>` (or any other tag)
 * in the snippet therefore renders as literal text.
 */
export function renderSnippet(
  snippet: string,
  keyPrefix = 'snippet',
): ReactNode[] {
  const nodes: ReactNode[] = []
  let marked = false

  snippet.split(MARK_TAG).forEach((part, index) => {
    if (part === '') return
    const tag = part.toLowerCase()
    if (tag === '<mark>') {
      marked = true
      return
    }
    if (tag === '</mark>') {
      marked = false
      return
    }
    nodes.push(
      marked ? <mark key={`${keyPrefix}-${index}`}>{part}</mark> : part,
    )
  })

  return nodes
}
