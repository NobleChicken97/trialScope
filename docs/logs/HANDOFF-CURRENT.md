# HANDOFF — current state (updated 2026-12-15)

Read this first. Everything below is verified unless marked unverified.

## TL;DR

- **Live production = 1.8.0**, commit `5f8e3a6` (`main == origin/main`).
  CI green (`49490564509`). Deployed to distribution `E3L4JHOIY7D944`,
  invalidations `I839U2PEYOLUXMANJTMJB66J4R` then
  `IF3UCE3NE18EEPUD7YTLZTRDQZ` (the second carried the error-focus fix).
- **Working tree is clean on `main`.** The old `wip/ui-polish` branch was
  fast-forwarded into `main`; it can be deleted.
- All gates were run on this tree before push: eslint clean, **522 tests / 58
  files**, build + prerender, `ui audit: OK` (dist, 115 states, 48 API-width
  cells skipped by design), `browser QA: OK` (dist), `public smoke: OK`.
- Production re-verification of the final build: `browser QA: OK`,
  **`ui audit: OK`** (48 API-dependent width cells skipped by design).

## What shipped in 1.8.0

- **Schematics root cause**: stage rects opaque (`--color-schematic-surface`);
  connectors/arrows/rules emitted before stage groups in `CriteriaSchematic`,
  `EligibilityFlow`, `ArchitectureDiagram`; uniform geometry (match columns
  `y=44,h=148`; FIG. 03 wide `y=36,h=86`, narrow `x=44,w=296,h=64`); labels fit
  (`MEDS · LABS`); `<title>` tooltips replaced with `aria-label` + `<desc>`.
- **Underline rule**: `.term-link--key` (KEY TERMS set) keeps the dotted accent
  underline at rest; every other term underlines on hover/focus only. Parsed
  span `<mark>` has no underline.
- **`scripts/ui_audit.mjs`**: routes × 320/390/768/1024/1280/1440 × dark/light
  × interaction states; checks overflow, text clipping, out-of-viewport, text
  and control overlap (text ranges), touch targets <24px, focus + sticky-header
  occlusion, SVG geometry, broken images, duplicate ids, dangling ARIA refs,
  console/CSP/network, axe; screenshots + deduplicated JSON report; 429 = skip.
- **Product fixes from the audit**: result titles wrap (no 2-line clamp);
  `RankingExplanation` panel always in DOM (`hidden={!open}`) so
  `aria-controls` resolves; `scroll-padding-top:6rem`; 24px hit areas for
  prose/list/glossary/footer/reference links; responsive latency grid;
  validation/server-error alerts in Match, Search and TrialDetail take focus
  and `scrollIntoView({block:'center'})` so a failed submit on a phone is seen.
- **Key-term underline** and **ranking explainability** (1.7.0) are live.

## Next steps

1. All gates are green on the live 1.8.0. Delete the merged branch:
   `git branch -d wip/ui-polish` (if it still exists).
2. Re-run the gates only when you change something:
   `node "\\wsl.localhost\Ubuntu\root\projects\trialscope\scripts\ui_audit.mjs" --base https://trialscope.noblechicken.me`
3. Optional product next steps (pick with the owner): hydration for
   fragment-carrying visits; true HTTP 404 at the edge (viewer-response
   function + distribution update); stale `demo/harmful-change` branch (its CI
   run fails by design); the `9,000` snapshot when the index is rebuilt.
4. Security follow-up: GitHub support purge request for pre-rewrite SHAs
   (`a9368d3`, `37dd435`) — paste-ready text in
   `docs/logs/SESSION-2026-12-14.md`. The 09:00 reminder fired 2026-12-15;
   confirm with the owner whether it was filed.

## Environment facts

- Repo WSL2: `/root/projects/trialscope` (`\\wsl.localhost\Ubuntu\root\projects\trialscope`).
  Session cwd: `C:\Users\arpan\Desktop\projects\project X\browser_medial`.
- Shell scripts: write to `\\wsl.localhost\Ubuntu\tmp\x.sh`, run
  `wsl -d Ubuntu -e bash -lc "bash /tmp/x.sh"`. `cargo` needs
  `export PATH="$HOME/.cargo/bin:$PATH"`.
- Browser scripts use **Windows node** (v26 has WebSocket); WSL node is v18.
  Run from PowerShell; `--dist` takes the UNC dist path; `--base` audits
  production. Screenshots + JSON reports go to `qa-shots/` (gitignored).
- `gh` and AWS CLI live on Windows only. AWS profile `arpan` has
  `RequireMFAForSensitiveActions` attached: S3/CloudFront/SSM allowed, IAM and
  billing denied without MFA by design.
- Push: set `$env:GIT_TOKEN = (gh auth token); $env:WSLENV = "GIT_TOKEN"` then
  run a script that writes `/tmp/askpass.sh` (`echo "$GIT_TOKEN"`), exports
  `GIT_ASKPASS=/tmp/askpass.sh GIT_TERMINAL_PROMPT=0`, `git push origin main`.
- Web deploy: `cd web && VITE_API_BASE= npm run build`; copy `dist` to
  `C:\Users\arpan\AppData\Local\Temp\ts-dist-<ver>`; PowerShell
  `aws s3 sync <dir> s3://browspriv-522412052856-staging-site --delete --quiet`;
  `aws cloudfront create-invalidation --distribution-id E3L4JHOIY7D944 --paths "/*"`;
  wait invalidation; then `browser_qa.mjs --base …` and `ui_audit.mjs --base …`.
- Server deploy (only if Rust changed): copy
  `target/release/browspriv-server` to Windows temp, upload to
  `s3://browspriv-522412052856-staging-artifacts/bin/browspriv-server`, SSM
  `AWS-RunShellScript` `commands=["sudo browspriv-sync"]` on
  `i-0ac5378c6f4d51aac`.
- CloudFront function `browspriv-spa-rewrite`: known routes → shells, other
  extensionless paths → `/404/index.html`. CLI quirk: `get-function` takes the
  outfile as a positional arg; config JSON via `file://`; `publish-function` is
  separate. Terraform `infra/modules/cdn/main.tf` mirrors live. Never run a
  full `terraform apply` (EC2 replacement drift).
- CI is near the monthly minutes cap: each push ≈ 25 billable minutes. Docs-only
  commits can use `[skip ci]` in the subject.
- OpenCode config: `browser_medial\opencode.json` and
  `~/.config/opencode/opencode.jsonc` both `opencode-go/deepseek-v4.1-flash`,
  no variant. Global `AGENTS.md` rule **H0** auto-reads this file.

## Known residuals (deliberate)

- Unknown paths return HTTP 200 at the edge (404 content + `noindex`).
- Fragment-state and light-palette visits skip hydration (client render, still
  correct).
- `demo/harmful-change` stale branch, failing CI by design; carries only the
  accepted IaC account-ID occurrences.
- Account ID remains literal in 11 tracked IaC/script files (names live AWS
  resources) — accepted, recorded in `AUDIT.md` Appendix D.
- Trial detail "Why it matched" snippet can begin with a leading ellipsis.
- `docs/logs/SEO.md` may still mention head-only shells.
