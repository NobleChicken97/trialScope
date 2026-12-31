# Releasing

Releases are cut by [`.github/workflows/release.yml`](../.github/workflows/release.yml)
(Roadmap 6.4 E4). Pushing a `v*` tag builds the server binary, generates
CycloneDX SBOMs for the Rust, Node and Python dependencies, creates GitHub
build-provenance attestations for every asset, and prepares a **draft**
GitHub Release. Nothing becomes public until a maintainer reviews the draft
and publishes it.

## Before tagging

1. Bump the version with `bash scripts/version.sh set X.Y.Z` and confirm
   `bash scripts/version.sh check` passes (VERSION, Cargo.toml,
   web/package.json, python/pyproject.toml and the OpenAPI version agree).
2. Add the `## [X.Y.Z] - YYYY-MM-DD` section to [CHANGELOG.md](../CHANGELOG.md).
   The workflow extracts exactly that section as the draft release notes and
   fails if it is missing or empty.
3. Make sure CI is green on the commit being tagged. The release workflow
   does not re-run the test suites.
4. Optionally exercise the pipeline first with a manual dry run (below).

## Cutting a release

```bash
git tag -a vX.Y.Z -m "vX.Y.Z"   # annotated tag; see "Signed tags" below
git push origin vX.Y.Z
```

The tag must be exactly `v` + the contents of `VERSION`; a mismatch fails
the workflow before anything builds. The workflow then:

1. Installs the Rust toolchain pinned in `rust-toolchain.toml` and builds
   `browspriv-server` (`cargo build --release --locked -p browspriv-server`).
2. Packages `browspriv-server-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz`
   (binary, `LICENSE`, `README.md`, `VERSION`) plus a `.sha256` file.
3. Generates three CycloneDX SBOMs:
   - Rust: `cargo-cyclonedx` (`--format json --spec-version 1.6`). Run at
     the workspace root it writes `<crate>.cdx.json` beside each member
     manifest, so the workflow takes `crates/server/browspriv-server.cdx.json`
     (the shipped binary's full dependency graph) as `sbom-rust.cdx.json`.
   - Node: `@cyclonedx/cyclonedx-npm` in `web/`, after `npm ci` (the tool
     shells out to `npm ls` and fails without an installed tree), giving
     `sbom-node.cdx.json`.
   - Python: `cyclonedx-py requirements python/requirements.txt` (the nested
     `-r ranker/requirements.txt` resolves relative to that file), giving
     `sbom-python.cdx.json`.
   Each SBOM is validated in-workflow (`bomFormat` is `CycloneDX`,
   components are non-empty, and `browspriv-server` / `react` / `lightgbm`
   are present for Rust / Node / Python respectively); a bad SBOM fails the
   run instead of shipping.
4. Attests all five assets (tarball, checksum, three SBOMs) with
   `actions/attest-build-provenance@v4`.
5. Uploads the assets as workflow artifacts (30-day retention).
6. Creates a **draft** release titled `TrialScope X.Y.Z` with the CHANGELOG
   notes and all five assets attached. If a release for the tag already
   exists, the workflow fails rather than overwriting it.

Review the draft, then publish it from the GitHub Releases page.

## Dry runs (no tag needed)

Actions → Release → Run workflow. A manual `workflow_dispatch` always
behaves as a dry run (the default), even if `dry_run` is set to false:

- it builds, generates and validates the SBOMs, attests the assets, and
  uploads them as workflow artifacts (30 days);
- it never creates a GitHub Release.

Publishing is only possible from a `v*` tag push. Use a dry run after
changing the workflow itself, before the next real tag.

## Verifying a release

```bash
# Download the assets (adjust the tag)
gh release download vX.Y.Z --repo NobleChicken97/trialScope

# Checksum: the .sha256 file contains "<hash>  <tarball>", so this works
# when both files are in the same directory
sha256sum -c browspriv-server-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256

# Build provenance for any asset (tarball, checksum, or SBOM)
gh attestation verify browspriv-server-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz \
  --repo NobleChicken97/trialScope

# Inspect an SBOM
python3 -c "import json; d=json.load(open('sbom-rust.cdx.json')); \
print(d['bomFormat'], len(d['components']))"
```

## Signed tags

Tags are **annotated but not signed**: `git tag -v v1.13.0` reports
"no signature found" (verified 2027-01-01), and the release workflow
therefore does not claim a signed tag. Configuring commit/tag signing
(`tag.gpgSign` or SSH signing) and re-verifying with `git tag -v` is a
follow-up; until then, provenance rests on the GitHub attestations above,
not on the tag signature.

## Permissions and pitfalls

- Top-level permissions are `contents: read`. The single release job adds
  `contents: write` (draft release creation), `id-token: write` and
  `attestations: write` (provenance). No secrets are used; `gh` runs on the
  workflow's built-in `GITHUB_TOKEN`.
- Action/tool versions mirror [CI.md](CI.md) where CI has an equivalent
  (`actions/checkout@v7`, `actions/setup-python@v7`,
  `actions/setup-node@v7`, `cargo install --locked` for the SBOM tool).
  CI has no cargo cache, so the release workflow has none either.
- `cargo-cyclonedx` has no `--output` flag in 0.5.10; per-crate
  `<crate>.cdx.json` files beside each `Cargo.toml` are its native output
  (see step 3 above).
- To abandon a bad draft: delete the draft release on GitHub and delete
  the tag, fix forward, and tag a new version. Published releases and tags
  are never rewritten.
