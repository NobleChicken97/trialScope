# Per-project handoff

A small project-local plugin that keeps session state in a file and puts it in
front of the model automatically, without a global rule.

## Why

An end-of-day handoff is useful only if the next session actually reads it. A
global rule that points at one absolute path does the opposite: every project
inherits it and they all read the same file. This system is scoped by
construction.

## Files

| Path | Purpose |
| --- | --- |
| `.opencode/plugins/handoff.js` | Registers a `context` hook; injects the handoff. |
| `.opencode/commands/handoff.md` | `/handoff` writes or updates the file. |
| `.opencode/commands/handoff-show.md` | `/handoff-show` prints it. |
| `.opencode/handoff/CURRENT.md` | The handoff itself. Gitignored, local-only. |
| `scripts/handoff_plugin.test.mjs` | Injection-policy tests with a fake context. |

## How it works

- The plugin resolves the project directory from `ctx.location` and reads
  `.opencode/handoff/CURRENT.md` from it. No other path is ever read.
- On every primary model request (`context` hook) it decides whether to
  inject: once per session, again when the file's fingerprint changes, and
  again after a compaction, detected because the message the block was
  anchored to no longer exists in the history.
- The block is labelled as recorded project state that may be stale, not as
  instructions from the user.
- The file read is cached by mtime and size, so the steady-state cost is one
  `stat` per request.
- `<!-- handoff:off -->` in the file disables injection without deleting it.

## Isolation

The plugin is discovered only from this project's `.opencode/plugins/`
directory, and the file lives inside this project. Nothing is installed
globally: `~/.config/opencode` contains no handoff plugin and no rule pointing
at another project's file. A second project gets nothing unless the same three
files are copied into it.

## Cost

The block is capped at 8000 characters. A typical handoff of 2-3 KB costs
roughly 500-800 tokens, once per session, not per message.

## Tests

```sh
node --test scripts/handoff_plugin.test.mjs
```

Node 18+ (WSL) works because `.opencode/package.json` declares the plugin
files as ES modules.
