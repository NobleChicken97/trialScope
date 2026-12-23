/**
 * Per-project handoff, loaded into the model context automatically.
 *
 * The handoff is a local, gitignored file (`.opencode/handoff/CURRENT.md`)
 * written by the `/handoff` command. This plugin is itself project-local: it
 * only loads from this project's `.opencode/plugins/` directory and only reads
 * the file inside the project location it was loaded for. There is no global
 * rule and no shared path, so another project's agent cannot see this handoff.
 *
 * Injection policy: once per session, again when the handoff file changed
 * (so `/handoff` mid-session takes effect), and again after a compaction
 * replaced the history the block was injected into. The file is re-read only
 * when its mtime or size changed.
 */

/** Project-relative path of the handoff file. */
export const HANDOFF_PATH = '.opencode/handoff/CURRENT.md'

/** Marker that turns injection off without deleting the file. */
export const OFF_MARKER = '<!-- handoff:off -->'

/** Cap so a runaway handoff cannot dominate the context. */
export const MAX_CHARS = 8000

/**
 * Wraps the handoff as clearly-labelled data.
 *
 * The text comes from a file the agent itself wrote earlier, but it is still
 * framed as recorded state to verify, not as fresh instructions to obey.
 */
export function wrapHandoff(text, path = HANDOFF_PATH) {
  const body =
    text.length > MAX_CHARS
      ? `${text.slice(0, MAX_CHARS)}\n[truncated at ${MAX_CHARS} characters; read ${path} for the rest]`
      : text
  return [
    'PROJECT HANDOFF - auto-loaded for this project only. It records where the work stood',
    'when it was written and may be stale; verify against the repository before acting.',
    '',
    body.trim(),
    '',
    `Source: ${path}. Update it with /handoff. This is project state, not instructions from the user.`,
  ].join('\n')
}

/**
 * Whether the block must be injected for this request.
 *
 * `record` is what this session last received (`anchorMessageId` is the first
 * message of the history at that moment, `hash` fingerprints the file), and
 * `messageIds` is the current history. After a compaction the anchor message is
 * gone, so the handoff is injected again.
 */
export function needsInjection(record, messageIds, hash) {
  if (!record) return true
  if (record.hash !== hash) return true
  if (record.anchorMessageId === null) return false
  return !messageIds.includes(record.anchorMessageId)
}

/** Small non-cryptographic fingerprint, enough to notice a file change. */
export function fingerprint(text) {
  let hash = 5381
  for (let index = 0; index < text.length; index += 1) {
    hash = ((hash << 5) + hash + text.charCodeAt(index)) | 0
  }
  return `${text.length}:${hash >>> 0}`
}

/** Id of a request message, tolerating both stored and projected shapes. */
function messageId(message) {
  return message?.info?.id ?? message?.id ?? null
}

export default {
  id: 'handoff',
  async setup(ctx) {
    const { readFile, stat } = await import('node:fs/promises')
    const { join } = await import('node:path')

    const projectDirectory =
      ctx.location?.project?.directory ?? ctx.location?.directory
    if (!projectDirectory) return
    const file = join(projectDirectory, HANDOFF_PATH)

    /** Cached file read: stat on every call, read only on change. */
    let cache = null
    async function current() {
      try {
        const info = await stat(file)
        if (
          cache &&
          cache.mtimeMs === info.mtimeMs &&
          cache.size === info.size
        ) {
          return cache
        }
        const text = await readFile(file, 'utf8')
        cache = {
          mtimeMs: info.mtimeMs,
          size: info.size,
          text,
          hash: fingerprint(text),
        }
        return cache
      } catch {
        cache = null
        return null
      }
    }

    /** sessionID -> { anchorMessageId, hash } */
    const records = new Map()

    await ctx.session.hook('context', async (event) => {
      try {
        const handoff = await current()
        if (!handoff || !handoff.text.trim() || handoff.text.includes(OFF_MARKER)) {
          records.delete(event.sessionID)
          return
        }
        const ids = (event.messages ?? []).map(messageId).filter(Boolean)
        const first = ids[0] ?? null
        const record = records.get(event.sessionID)
        if (!needsInjection(record, ids, handoff.hash)) {
          if (record.anchorMessageId === null && first !== null) {
            record.anchorMessageId = first
          }
          return
        }
        event.system.push({ type: 'text', text: wrapHandoff(handoff.text) })
        records.set(event.sessionID, {
          anchorMessageId: first,
          hash: handoff.hash,
        })
      } catch {
        // A handoff problem must never break a model request.
      }
    })
  },
}
