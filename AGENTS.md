# TrialScope project rules

Project-local instructions for work in this repository. These extend the global
rules in `~/.config/opencode/AGENTS.md`; where they conflict, the global rules
win except for versioning numbers, which only this file defines.

Read first for any non-trivial work: `docs/ROADMAP.md` (ordered programme),
`docs/checkpoints.md` (gates), `docs/PRD.md` (product spec as amended), and
`docs/research/VERSIONING.md` (versioning rationale and citations).

## Versioning (project-local)

There is **one product version**, Semantic Versioning `MAJOR.MINOR.PATCH`. It is
canonical in the root `VERSION` file (one line, no `v`, no build metadata).

Mirrors that must always equal `VERSION`, updated in the same commit:

| File | Field |
|---|---|
| `VERSION` | whole file |
| `Cargo.toml` | `[workspace.package] version` (all crates inherit it) |
| `web/package.json` | `version` |
| `python/pyproject.toml` | `[project] version` |
| `docs/api/openapi.yaml` | `info.version` (not `openapi:`, which is the spec version) |

Internal path dependencies in `crates/*/Cargo.toml` also carry a
`version = "<product version>"` requirement (cargo-deny bans wildcards), so
`scripts/version.sh set` rewrites those too. Never leave one behind at an old
version: a workspace bump then makes `cargo check` fail to resolve.

Check it before committing a release and let CI check it on every push:

```sh
bash scripts/version.sh check
bash scripts/version.sh set X.Y.Z   # rewrites VERSION + mirrors
cargo check --workspace             # updates Cargo.lock; never hand-edit it
```

### Bump rules

- **MAJOR** — a breaking change to a public contract: HTTP API shape, CLI flags,
  or a data format an external consumer depends on. Ship a new API path major
  (`/api/v2`) alongside the old one instead of breaking `/api/v1` in place.
- **MINOR** — additive: a new endpoint, field, optional parameter, feature, or a
  deprecation.
- **PATCH** — a bug fix, performance fix, refactor, or security fix with no
  contract change.
- Internal format changes that ship atomically with tested rollback are MINOR or
  PATCH with a format bump; they are not automatically a product MAJOR.
- Docs/CI/test-only changes are not released and do not bump.

Conventional Commits are the input signal: `feat:` = MINOR, `fix:` = PATCH,
`feat!:` or a `BREAKING CHANGE:` footer = MAJOR.

### What is versioned separately

Never confuse "the version" with these; always name the artifact:

- API contract major in the path: `/api/v1` (additive changes stay in v1)
- Segment format: an integer in the code (`FORMAT_VERSION`), currently 3
- Store schema and rules layout: their own versions in their manifests
- Eligibility parser version (produces the rules artifact)
- Index generation directories (`data/indexes/v2`, `v3`) — build labels for
  rollback, not compatibility versions. Renaming one is not a version bump.

### Release workflow (exact order)

1. Move the `Unreleased` entries in `CHANGELOG.md` under the new version with
   today's date; empty sections are removed. One bullet per notable change,
   written for a user or operator. Put breaking changes first under `Changed`,
   say what breaks, and give the migration step.
2. `bash scripts/version.sh set X.Y.Z`, then `cargo check --workspace`.
3. Commit everything version-related as `chore(release): X.Y.Z`.
4. Push `main` and watch CI for that exact commit to green (global W17).
   Never tag a commit whose CI is red or still running.
5. Tag annotately: `git tag -a vX.Y.Z -m "TrialScope X.Y.Z"` and push the tag.
6. Deploy that tag and verify `/api/v1/stats` plus the custom domain.
7. **Never move or delete a pushed tag.** A bad release is rolled back by
   redeploying the previous tag; a bad tag that is already pushed stays, and
   the fix ships as the next PATCH. A tag on the wrong commit that was never
   pushed may be deleted locally.

The first release under this policy is `1.1.0`. The existing `v1.0` tag is
history and is never moved or renumbered. Pre-releases use `X.Y.Z-rc.N`.

## Project operational rules learned the hard way

- **Terraform:** always run a full `plan` and read the destroy/replacement list
  before `apply`. Never use `-target` when the target depends on a module that
  carries a replace-on-change resource (it replaced the EC2 instance on
  2026-12-09; see `docs/logs/CP12-SECURITY-APPLIED.md`).
- **Custom domain:** hostnames in Terraform (`domain_name`, tfvars) must be
  lowercase. DNS/ACM are case-insensitive, but Terraform treats case as a
  different domain and forces certificate replacement.
- **Heavy data jobs:** before writing `data/judged/**`, `data/parsed/**`, or
  `data/indexes/**`, check `pgrep -af` for another writer. Code in disjoint
  crates can run in parallel; data jobs on the same path cannot.
- **Shell quoting:** write complex WSL commands to a `.sh` file under `/tmp`
  and run `wsl -d Ubuntu -e bash /tmp/x.sh`. Long inline PowerShell quoting
  mangles pipes, quotes, and heredocs.
- **Numbers:** a number may enter `README.md` only if it appears in
  `docs/benchmarks/summary.md` or another measured doc. `scripts/claims_check.py`
  enforces this; run it before pushing docs.
- **Handoff:** session state for this project lives in
  `.opencode/handoff/CURRENT.md` (gitignored, injected automatically by
  `.opencode/plugins/handoff.js`). Write it with `/handoff`, read it with
  `/handoff-show`. It never contains secrets or personal data, and it is
  project-local by design: do not add a global rule pointing at it.

## Hosting paused: local-testing-first (2026-12-28)

Live AWS hosting was taken down when the cloud credits expired;
`https://trialscope.noblechicken.me` is offline until a new deployment target
is chosen. Until then:

- Verify product changes with the local stack: `make local-smoke` (starts the
  API on 127.0.0.1:8080 and the built web app on 127.0.0.1:3000, runs
  `scripts/public_smoke.py`, stops, exits non-zero on failure). Use
  `make local` for manual checks. Full workflow:
  `docs/runbooks/local-testing.md`.
- Do not run the deploy runbooks, Terraform apply, or `scripts/public_smoke.py`
  against production; nothing is serving there. The supported local form is
  `public_smoke.py --base http://127.0.0.1:<port> --origin <build origin>`,
  which `make local-smoke` passes for you.
- Keep `infra/` and `docs/runbooks/deploy.md` for the next deployment target;
  do not rewrite deployment history or remove the production defaults.
- Deployment is paused, not the commit workflow: commits at checkpoints get
  pushed (global W17), with the CI run for the pushed commit watched.

## W16 additions for this project

- [ ] `bash scripts/version.sh check` passes (VERSION mirrors agree)
- [ ] `CHANGELOG.md` updated in the same commit as any release bump
- [ ] No pushed tag was moved or deleted
- [ ] Full Terraform plan reviewed (no unexpected destroy/replace) before apply
- [ ] While hosting is paused: `make local-smoke` passes (or the reason it could not run is stated)
