# HANDOFF — current state (written 2026-12-14, end of day)

Read this first, then resume at "Next steps". Everything below was verified
today unless marked otherwise.

## TL;DR

- **Live production = 1.7.0**, commit `c4e9d76` (also `main` and `origin/main`).
  CI on `c4e9d76` is green (`49338821411`).
- **Work in progress** is committed on branch **`wip/ui-polish`** (`70c4209`),
  NOT deployed. It contains the schematic root-cause fixes, the key-term
  underline rule, `browser_qa.mjs` geometry invariants and a `scripts/ui_audit.mjs`
  scaffold. Verified on the branch: eslint clean, **58 files / 521 tests**,
  build + prerender ok, `browser QA: OK`. `ui_audit.mjs` has syntax OK but has
  NOT been run to green yet.
- Nothing is half-committed: working tree is clean.

## Next steps (in order)

1. `git checkout wip/ui-polish` (already checked out if you resume in place).
2. Run the new auditor against the built dist — this is the unfinished task:
   ```powershell
   cd \\wsl.localhost\Ubuntu\root\projects\trialscope\web
   # in WSL: VITE_API_BASE= npm run build
   node "\\wsl.localhost\Ubuntu\root\projects\trialscope\scripts\ui_audit.mjs" --dist "\\wsl.localhost\Ubuntu\root\projects\trialscope\web\dist"
   ```
   The worker implementing `ui_audit.mjs` was interrupted; treat the script as
   **unverified** until it runs end-to-end. Fix every real violation it reports
   (root cause, no exclusions), re-run until `ui audit: OK`.
3. Re-run the other gates: `scripts/browser_qa.mjs --dist …` (must stay
   `browser QA: OK`), `scripts/seo_perf_audit.mjs --dist …`, `npm run lint`,
   `npx vitest run`, `python3 scripts/public_smoke.py` (production, read-only).
4. Version bump to **1.8.0** (`bash scripts/version.sh set 1.8.0`, then
   `cargo check --workspace`, then `bash scripts/version.sh check`) and a
   CHANGELOG entry covering: schematic parent-cause fix, key-term underline
   restored, `ui_audit.mjs`.
5. Deploy web (see Deploy commands), verify live: `/match` flow screenshot,
   trial sheet criteria underlined only for key terms, FIG. 03 zoom clean
   (no arrows through boxes), `browser_qa.mjs --base` and `ui_audit.mjs --base`
   against production.
6. Commit on `main` (fast-forward `wip/ui-polish` or merge), push with the
   askpass recipe, and **watch the CI run for that exact commit** (`gh run watch`).
7. Update `docs/logs/DESIGN.md` (add T24) and `docs/logs/SESSION-2026-12-14.md`.

## What is on `wip/ui-polish` (70c4209)

- **Schematics (root cause)**: all stage rects now opaque (`--color-schematic-surface`);
  every connector/arrow/rule is emitted BEFORE the stage groups in
  `CriteriaSchematic.tsx`, `EligibilityFlow.tsx`, `ArchitectureDiagram.tsx`
  (and swept `PipelineDiagram.tsx`). Match flow columns share `y=44, h=148`;
  FIG. 03 wide boxes share `y=36, h=86`, narrow `x=44, w=296, h=64`; labels fit
  (`MEDICATIONS · LABS` → `MEDS · LABS`); `<title>` tooltips replaced by
  `aria-label` + `<desc>`.
- **Underline**: `.term-link--key` (only the KEY TERMS set) keeps dotted accent
  underline at rest; other terms underline on hover/focus only.
- **Harness**: `browser_qa.mjs` gained SVG geometry invariants (opaque rects,
  text inside box, aligned stages, paths not intersecting text) and a
  text-overflow sweep on all routes at 1280/390; screenshots saved to
  `qa-shots/` (gitignored).
- **`scripts/ui_audit.mjs`**: 72 KB scaffold by the interrupted worker —
  syntax ok, NOT validated.

## Environment facts you need

- Repo is WSL2: `/root/projects/trialscope` (Windows
  `\\wsl.localhost\Ubuntu\root\projects\trialscope`). Session cwd is
  `C:\Users\arpan\Desktop\projects\project X\browser_medial`.
- Shell scripts: write to `/tmp/x.sh` (via the WSL path) then
  `wsl -d Ubuntu -e bash -lc "bash /tmp/x.sh"`. `cargo` needs
  `export PATH="$HOME/.cargo/bin:$PATH"` inside the script.
- Browser scripts (`browser_qa.mjs`, `seo_perf_audit.mjs`, `ui_audit.mjs`) run
  with **Windows node** (v26 has `WebSocket`); WSL node is v18. Run them from
  PowerShell, `--dist` accepts a WSL UNC path. They serve `/api` via a proxy to
  production.
- `gh` is on Windows only (PowerShell). AWS CLI is on Windows only (profile
  `arpan`), with the `RequireMFAForSensitiveActions` policy attached — S3,
  CloudFront and SSM work; IAM/billing calls are denied without MFA (by design).
- Push recipe (PowerShell):
  ```powershell
  $env:GIT_TOKEN = (gh auth token); $env:WSLENV = "GIT_TOKEN"
  wsl -d Ubuntu -e bash -lc "bash /tmp/push.sh"
  ```
  where `/tmp/push.sh` writes `/tmp/askpass.sh` (echo `$GIT_TOKEN`), exports
  `GIT_ASKPASS=/tmp/askpass.sh`, `GIT_TERMINAL_PROMPT=0`, and runs
  `git push origin main`.
- Web deploy: `cd web && VITE_API_BASE= npm run build`; copy `dist` to
  `C:\Users\arpan\AppData\Local\Temp\ts-dist-<ver>`; PowerShell
  `aws s3 sync <dir> s3://browspriv-522412052856-staging-site --delete --quiet`;
  `aws cloudfront create-invalidation --distribution-id E3L4JHOIY7D944 --paths "/*"`;
  wait `invalidation-completed` before verifying.
- Server deploy (only when Rust changed): copy
  `target/release/browspriv-server` to Windows temp, `aws s3 cp … s3://browspriv-522412052856-staging-artifacts/bin/browspriv-server`,
  then SSM `send-command` `AWS-RunShellScript` `commands=["sudo browspriv-sync"]`
  on `i-0ac5378c6f4d51aac`.
- CloudFront function `browspriv-spa-rewrite` maps known routes
  (`/`, `/search`, `/match`, `/about`, `/info`, `/glossary`) to shells and
  everything else extensionless to `/404/index.html`. `get-function` takes the
  outfile as a POSITIONAL arg in this CLI; config JSON must be passed via
  `file://` (PowerShell strips quotes); publish is a separate
  `publish-function` call. Terraform source in `infra/modules/cdn/main.tf`
  mirrors the live function. Do **not** run a full `terraform apply` (EC2
  replacement drift).
- CI minutes are near the monthly cap; each push costs ~25 billable minutes.
  Node 20 deprecation warning is gone (actions bumped to v7).
- A reminder is scheduled for **2026-12-15 09:00 IST** (`aut_274a38e12001uaDi7hfS15akun`)
  to file the GitHub support purge request for the pre-rewrite SHAs
  (`a9368d3`, `37dd435`). The paste-ready text is in
  `docs/logs/SESSION-2026-12-14.md`.
- OpenCode config: `browser_medial\opencode.json` and
  `~/.config/opencode/opencode.jsonc` both pin
  `opencode-go/deepseek-v4.1-flash` with no `variant` (default thinking).

## Known residuals (deliberate, documented)

- Unknown paths return HTTP 200 at the edge (404 content + `noindex`); a true
  404 status needs a viewer-response function + distribution update.
- Hydration is skipped for visits carrying fragment state or light palette
  (they render client-side, still correct, slightly slower first paint).
- `main` has a stale branch `demo/harmful-change` whose CI run fails by design;
  the branch carries only the accepted IaC occurrences of the account ID.
- Account ID remains literal in 11 tracked IaC/script files (names live AWS
  resources). Accepted; record in `AUDIT.md` Appendix D.
- `docs/logs/SEO.md` describes the 5-URL sitemap but may still mention old
  head-only wording — check when touching docs.
- Trial detail "Why it matched" snippet can begin with a leading ellipsis; not
  fixed.

## Verified product state live (1.7.0)

- Routes `/`, `/search`, `/match`, `/about`, `/info`, `/glossary` all serve
  prerendered bodies; 404 shell for unknown paths; `/match` has its own
  canonical.
- Match API rejects `male + pregnant` with 400; form blocks it too.
- Reference layer: 65 cited terms, key terms underlined (1.8.0 branch), raw
  criteria clickable, reference panel with Escape/focus return.
- Search results explain ranking (summary + table, sum/score = 1.000000
  verified on two live trials).
- FIG. 03 zoom 1.35 (1.8.0 fixes transparency/paint order).
- Public smoke OK; browser QA OK on production (1.7.0).
