/**
 * Tests for the project-local handoff plugin.
 *
 * Run with a Node that strips nothing and imports ESM directly:
 *   node --test scripts/handoff_plugin.test.mjs
 *
 * The plugin is exercised against a fake plugin context, so this checks the
 * injection policy (once per session, after compaction, after a file change,
 * never across projects) without needing a running OpenCode server.
 */
import assert from 'node:assert/strict'
import { mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, it } from 'node:test'

import plugin, {
  HANDOFF_PATH,
  MAX_CHARS,
  OFF_MARKER,
  fingerprint,
  needsInjection,
  wrapHandoff,
} from '../.opencode/plugins/handoff.js'

const roots = []

/** A throwaway project with an optional handoff file. */
async function project(handoff) {
  const root = await mkdtemp(join(tmpdir(), 'handoff-test-'))
  roots.push(root)
  if (handoff !== undefined) {
    const file = join(root, HANDOFF_PATH)
    await mkdir(join(root, '.opencode', 'handoff'), { recursive: true })
    await writeFile(file, handoff)
  }
  return root
}

/** Registers the plugin against a fake ctx and returns the context hook. */
async function load(directory) {
  let hook = null
  const ctx = {
    location: { directory, project: { directory } },
    session: {
      hook: async (name, callback) => {
        assert.equal(name, 'context')
        hook = callback
        return { dispose: async () => {} }
      },
    },
  }
  await plugin.setup(ctx)
  assert.ok(hook, 'the plugin must register a context hook')
  return hook
}

/** One model request for a session with the given message ids. */
function request(sessionID, ids) {
  return {
    sessionID,
    agent: 'build',
    model: { providerID: 'p', modelID: 'm' },
    system: [],
    messages: ids.map((id) => ({ info: { id } })),
    options: {},
    tools: {},
  }
}

function injected(event) {
  return event.system.filter((part) => part.text?.includes('PROJECT HANDOFF'))
}

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })))
})

describe('handoff plugin', () => {
  it('injects the handoff once per session history', async () => {
    const hook = await load(await project('# Handoff\nNext: run the tests.'))
    const first = request('s1', ['m1'])
    await hook(first)
    assert.equal(injected(first).length, 1)
    assert.match(injected(first)[0].text, /Next: run the tests\./)

    const second = request('s1', ['m1', 'm2'])
    await hook(second)
    assert.equal(injected(second).length, 0)
  })

  it('injects again after a compaction replaced the anchored history', async () => {
    const hook = await load(await project('# Handoff\nState: mid-flight.'))
    await hook(request('s1', ['m1']))
    // Compaction: the old history is replaced by a summary message.
    const compacted = request('s1', ['summary-1'])
    await hook(compacted)
    assert.equal(injected(compacted).length, 1)
    // ...and not again on the next ordinary call.
    const next = request('s1', ['summary-1', 'm2'])
    await hook(next)
    assert.equal(injected(next).length, 0)
  })

  it('injects again when the handoff file changed', async () => {
    const root = await project('# Handoff\nold')
    const hook = await load(root)
    await hook(request('s1', ['m1']))
    await writeFile(join(root, HANDOFF_PATH), '# Handoff\nnew state')
    const after = request('s1', ['m1', 'm2'])
    await hook(after)
    assert.equal(injected(after).length, 1)
    assert.match(injected(after)[0].text, /new state/)
  })

  it('does nothing without a handoff file', async () => {
    const hook = await load(await project())
    const event = request('s1', ['m1'])
    await hook(event)
    assert.equal(injected(event).length, 0)
  })

  it('respects the off marker and whitespace-only files', async () => {
    const off = await load(await project(`# Handoff\n${OFF_MARKER}\nhidden`))
    const offEvent = request('s1', ['m1'])
    await off(offEvent)
    assert.equal(injected(offEvent).length, 0)

    const blank = await load(await project('   \n\n'))
    const blankEvent = request('s1', ['m1'])
    await blank(blankEvent)
    assert.equal(injected(blankEvent).length, 0)
  })

  it('never reads another project', async () => {
    const mine = await project('# Handoff\nmine')
    await project('# Handoff\nother project secret')
    const hook = await load(mine)
    const event = request('s1', ['m1'])
    await hook(event)
    assert.equal(injected(event).length, 1)
    assert.doesNotMatch(injected(event)[0].text, /other project secret/)
  })

  it('caps a runaway handoff', () => {
    const wrapped = wrapHandoff('x'.repeat(MAX_CHARS + 500))
    assert.ok(wrapped.length < MAX_CHARS + 600)
    assert.match(wrapped, /truncated at \d+ characters/)
  })
})

describe('needsInjection', () => {
  it('decides from anchor, hash and history', () => {
    const hash = fingerprint('a')
    assert.equal(needsInjection(undefined, ['m1'], hash), true)
    assert.equal(needsInjection({ anchorMessageId: 'm1', hash }, ['m1', 'm2'], hash), false)
    assert.equal(needsInjection({ anchorMessageId: 'm1', hash }, ['summary'], hash), true)
    assert.equal(needsInjection({ anchorMessageId: 'm1', hash }, ['m1'], fingerprint('b')), true)
    assert.equal(needsInjection({ anchorMessageId: null, hash }, ['m1'], hash), false)
  })
})
