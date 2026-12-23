---
description: Write or update the project handoff that loads automatically next session
---
Update this project's handoff file at `.opencode/handoff/CURRENT.md`. It is
local-only and gitignored, and a project-local plugin injects it into the model
context once per session and again after a compaction.

Write it from the current session state, in this exact shape, under 4 KB:

# Handoff
Updated: <date>

## State
What is done, what is in flight, and the exact commit/branch if known.

## Next steps
Ordered, concrete, each one small enough to start.

## Open questions
Anything the owner must decide, with the options and your recommendation.

## Last verified
The exact commands last run and their real results. Never write a claim you
did not verify.

## Do not
Things that look tempting but are wrong (paths not to touch, unsafe deploys,
stale assumptions), each with one line of why.

Rules:
- Ignore rule first: if this is a git repository, run `git check-ignore -q .opencode/handoff/CURRENT.md`. If it is NOT ignored, add `.opencode/handoff/` to `.gitignore` before writing the handoff, and say that you did. If this is not a git repository, skip this step.
- No secrets, credentials, tokens, account IDs, personal data or private URLs.
  Describe the need instead ("deploy credentials live outside the repo").
- Prefer specific file paths, command lines and numbers over prose.
- If the file would land in git status, stop: `.opencode/handoff/` must stay
  gitignored; do not commit it.
- Keep what still matters and delete what is resolved; this is a snapshot, not
  a log.

Extra notes from the owner, if any: $ARGUMENTS
