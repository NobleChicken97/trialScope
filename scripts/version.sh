#!/usr/bin/env bash
# version.sh - one product version for the whole repo (see AGENTS.md and
# docs/research/VERSIONING.md).
#
#   scripts/version.sh check   verify VERSION and every mirror agree
#   scripts/version.sh set X.Y.Z   rewrite VERSION and the mirrors
#
# Canonical: VERSION (repo root). Mirrors: Cargo.toml [workspace.package],
# web/package.json, python/pyproject.toml [project], docs/api/openapi.yaml
# info.version. After `set`, run `cargo check --workspace` so Cargo.lock picks
# up the workspace version; never hand-edit Cargo.lock.

set -euo pipefail
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

fail() { printf 'VERSION ERROR: %s\n' "$*" >&2; exit 1; }

canonical() { tr -d '\r\n[:space:]' < VERSION; }

cargo_version() {
  awk '
    /^\[workspace\.package\]/ { inpkg=1; next }
    /^\[/ { if (inpkg) exit }
    inpkg && /^version[[:space:]]*=/ { gsub(/"/, "", $3); print $3; exit }
  ' Cargo.toml
}

web_version() {
  awk -F'"' '/"version"[[:space:]]*:/ { print $4; exit }' web/package.json
}

python_version() {
  awk '
    /^\[project\]/ { inproj=1; next }
    /^\[/ { if (inproj) exit }
    inproj && /^version[[:space:]]*=/ { gsub(/"/, "", $3); print $3; exit }
  ' python/pyproject.toml
}

openapi_version() {
  awk '
    /^info:/ { ininfo=1; next }
    /^[^ ]/ { if (ininfo) exit }
    ininfo && /^[[:space:]]+version:/ { print $2; exit }
  ' docs/api/openapi.yaml
}

check() {
  local want cargo web py api ok=1
  want=$(canonical)
  [ -n "$want" ] || fail "VERSION file is empty"
  cargo=$(cargo_version); web=$(web_version); py=$(python_version); api=$(openapi_version)
  printf '%-28s %s\n' "VERSION (canonical)" "$want"
  printf '%-28s %s\n' "Cargo.toml workspace" "${cargo:-MISSING}"
  printf '%-28s %s\n' "web/package.json" "${web:-MISSING}"
  printf '%-28s %s\n' "python/pyproject.toml" "${py:-MISSING}"
  printf '%-28s %s\n' "openapi info.version" "${api:-MISSING}"
  [ "$cargo" = "$want" ] || { echo "MISMATCH: Cargo.toml" >&2; ok=0; }
  [ "$web" = "$want" ] || { echo "MISMATCH: web/package.json" >&2; ok=0; }
  [ "$py" = "$want" ] || { echo "MISMATCH: python/pyproject.toml" >&2; ok=0; }
  [ "$api" = "$want" ] || { echo "MISMATCH: docs/api/openapi.yaml info.version" >&2; ok=0; }
  [ "$ok" -eq 1 ] || fail "version mirrors disagree (run: scripts/version.sh set $want)"
  echo "VERSION OK: $want"
}

set_version() {
  local ver=${1:-}
  [[ $ver =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$ ]] || fail "usage: version.sh set X.Y.Z (no build metadata)"
  printf '%s\n' "$ver" > VERSION

  awk -v v="$ver" '
    /^\[workspace\.package\]/ { inpkg=1 }
    { if (inpkg && !done && /^version[[:space:]]*=/){ print "version = \"" v "\""; done=1; inpkg=0; next } print }
  ' Cargo.toml > Cargo.toml.tmp && mv Cargo.toml.tmp Cargo.toml

  awk -v v="$ver" '
    !done && /"version"[[:space:]]*:/ { sub(/"version": "[^"]*"/, "\"version\": \"" v "\""); done=1 }
    { print }
  ' web/package.json > web/package.json.tmp && mv web/package.json.tmp web/package.json

  awk -v v="$ver" '
    /^\[project\]/ { inproj=1 }
    { if (inproj && !done && /^version[[:space:]]*=/){ print "version = \"" v "\""; done=1; inproj=0; next } print }
  ' python/pyproject.toml > python/pyproject.toml.tmp && mv python/pyproject.toml.tmp python/pyproject.toml

  awk -v v="$ver" '
    /^info:/ { ininfo=1; print; next }
    { if (ininfo && !done && /^[[:space:]]+version:/){ print "  version: " v; done=1; ininfo=0; next } print }
  ' docs/api/openapi.yaml > docs/api/openapi.yaml.tmp && mv docs/api/openapi.yaml.tmp docs/api/openapi.yaml

  # Internal path dependencies carry a version requirement (cargo-deny bans
  # wildcards); keep them equal to the product version or the build breaks.
  for manifest in crates/*/Cargo.toml; do
    awk -v v="$ver" '
      /path = "\.\.\// && /version = / { sub(/version = "[^"]*"/, "version = \"" v "\"") }
      { print }
    ' "$manifest" > "$manifest.tmp" && mv "$manifest.tmp" "$manifest"
  done

  echo "Set version $ver in VERSION and mirrors."
  echo "Next: cargo check --workspace (updates Cargo.lock), then update CHANGELOG.md."
}

case ${1:-check} in
  check) check ;;
  set) set_version "${2:-}" ;;
  *) echo "usage: scripts/version.sh [check|set X.Y.Z]" >&2; exit 2 ;;
esac
