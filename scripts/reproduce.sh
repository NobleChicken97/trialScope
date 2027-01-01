#!/usr/bin/env bash
# reproduce.sh - one-command rebuild of the demo data artifacts.
#
# Runs the three documented pipeline stages (ingest -> eligibility -> index)
# from the pinned raw sample into a fresh output directory and writes a
# SHA256SUMS manifest over everything produced. See docs/REPRODUCIBILITY.md
# for the expected hashes at a given commit and how to verify them.
#
# Usage (from the repository root):
#   bash scripts/reproduce.sh [--raw PATH] [--out DIR] [--snapshot DATE]
#                             [--skip-verify]
#   make reproduce [ARGS="--raw PATH"]
#
# Defaults: --raw data/raw/sample-10000.jsonl --out data/repro
#           --snapshot 2026-12-06
#
# The output directory must be empty or not exist (exit 2 otherwise): the
# runbooks forbid overwriting published versions under data/, and it keeps
# the path strings embedded in the eligibility/index manifests stable.
# Expected hashes assume the default relative layout (data/repro/...).
set -euo pipefail
export LC_ALL=C

# Pinned input (docs/logs/CP3.md): CT.gov API v2 sample, snapshot 2026-12-06.
EXPECTED_RAW_SHA256="79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173"
EXPECTED_RAW_LINES=9000
DEFAULT_MEMORY_POSTINGS=8000000

RAW="data/raw/sample-10000.jsonl"
OUT="data/repro"
SNAPSHOT="2026-12-06"
SKIP_VERIFY=0

usage() {
    echo "usage: bash scripts/reproduce.sh [--raw PATH] [--out DIR] [--snapshot DATE] [--skip-verify]"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --raw)
            [ $# -ge 2 ] || { echo "error: --raw needs a value" >&2; exit 2; }
            RAW="$2"; shift 2 ;;
        --out)
            [ $# -ge 2 ] || { echo "error: --out needs a value" >&2; exit 2; }
            OUT="$2"; shift 2 ;;
        --snapshot)
            [ $# -ge 2 ] || { echo "error: --snapshot needs a value" >&2; exit 2; }
            SNAPSHOT="$2"; shift 2 ;;
        --skip-verify)
            SKIP_VERIFY=1; shift ;;
        -h | --help)
            usage; exit 0 ;;
        *)
            echo "error: unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

# Normalise OUT so the manifest path strings are exactly "data/repro/...".
while [ "${OUT%/}" != "$OUT" ]; do OUT="${OUT%/}"; done
while [ "${OUT#./}" != "$OUT" ]; do OUT="${OUT#./}"; done
[ -n "$OUT" ] || { echo "error: --out must not be empty" >&2; exit 2; }

# rustup installs cargo outside the default PATH of non-login shells.
if [ -d "$HOME/.cargo/bin" ]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

fetch_hint() {
    echo "Fetch it with: python3 scripts/fetch_registry_sample.py --limit 10000 --out data/raw/sample-10000.jsonl --expected-count $EXPECTED_RAW_LINES --expected-sha256 $EXPECTED_RAW_SHA256"
    echo "or copy sample-10000.jsonl from the maintainer archive to: $RAW"
    echo "The raw file is not committed (gitignored; see ATTRIBUTION)."
}

fail() {
    echo "error: $1" >&2
    exit 2
}

# --- Preconditions -----------------------------------------------------------
[ -f Cargo.toml ] && [ -f Makefile ] && [ -f python/ingest/cli.py ] \
    || fail "run this script from the repository root (Cargo.toml, Makefile and python/ingest/cli.py not found here)"

if [ -e "$OUT" ] && [ ! -d "$OUT" ]; then
    fail "--out exists and is not a directory: $OUT"
fi
if [ -d "$OUT" ] && [ -n "$(ls -A "$OUT")" ]; then
    fail "refusing to reuse non-empty --out directory: $OUT (remove it or pass a different --out)"
fi

[ -f "$RAW" ] || { echo "error: raw input not found: $RAW" >&2; fetch_hint >&2; exit 2; }

if [ "$SKIP_VERIFY" -eq 1 ]; then
    echo "warning: --skip-verify given, skipping raw sha256/line-count check" >&2
else
    command -v sha256sum >/dev/null 2>&1 || fail "sha256sum not found (install coreutils)"
    actual_sha256=$(sha256sum "$RAW" | awk '{print $1}')
    if [ "$actual_sha256" != "$EXPECTED_RAW_SHA256" ]; then
        echo "error: raw sha256 mismatch for $RAW" >&2
        echo "  expected: $EXPECTED_RAW_SHA256" >&2
        echo "  actual:   $actual_sha256" >&2
        fetch_hint >&2
        exit 2
    fi
    actual_lines=$(wc -l < "$RAW" | tr -d ' ')
    if [ "$actual_lines" != "$EXPECTED_RAW_LINES" ]; then
        echo "error: raw line count mismatch for $RAW: expected $EXPECTED_RAW_LINES lines, got $actual_lines" >&2
        fetch_hint >&2
        exit 2
    fi
    echo "raw input OK: $RAW (sha256 and $EXPECTED_RAW_LINES lines verified)"
fi

[ -x .venv/bin/python ] || fail ".venv/bin/python not found or not executable (create the venv, see docs/REPRODUCIBILITY.md)"
.venv/bin/python -c "import zstandard" 2>/dev/null \
    || fail "zstandard is not importable in .venv (install python/requirements.txt into .venv)"
command -v cargo >/dev/null 2>&1 \
    || fail "cargo not found (install Rust per rust-toolchain.toml, then re-run)"

# --- Environment -------------------------------------------------------------
echo "== environment =="
git_head=$(git rev-parse HEAD 2>/dev/null || echo "unknown")
git_dirty="clean"
if git status --porcelain 2>/dev/null | grep -q .; then
    git_dirty="dirty"
fi
echo "git HEAD:        $git_head ($git_dirty)"
echo "rustc:           $(rustc --version 2>/dev/null || echo missing)"
echo "cargo:           $(cargo --version 2>/dev/null || echo missing)"
echo "python:          $(.venv/bin/python --version 2>&1)"
echo "zstandard:       $(.venv/bin/python -c 'import zstandard; print(zstandard.__version__)')"
echo "snapshot:        $SNAPSHOT"
echo "raw:             $RAW"
echo "out:             $OUT"

# --- Pipeline ----------------------------------------------------------------
mkdir -p "$OUT"
started_at=$(date +%s)

echo "== stage 1/3: ingest =="
PYTHONPATH=python .venv/bin/python -m ingest.cli \
    --input "$RAW" \
    --out "$OUT/parsed" \
    --snapshot "$SNAPSHOT"

echo "== stage 2/3: eligibility rules =="
PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli \
    --input "$OUT/parsed" \
    --out "$OUT/eligibility"

echo "== stage 3/3: index =="
cargo run --release --locked -p browspriv-indexer --bin build_index -- \
    --store "$OUT/parsed" \
    --out "$OUT/index" \
    --memory-postings "$DEFAULT_MEMORY_POSTINGS"

# --- Checksums ---------------------------------------------------------------
echo "== SHA256SUMS =="
(cd "$OUT" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
(cd "$OUT" && sha256sum -c SHA256SUMS >/dev/null)
echo "SHA256SUMS verified OK"
elapsed=$(( $(date +%s) - started_at ))

# --- Summary -----------------------------------------------------------------
.venv/bin/python - "$OUT" <<'PY'
import json
import pathlib
import sys

out = pathlib.Path(sys.argv[1])
parsed = json.loads((out / "parsed" / "manifest.json").read_text(encoding="utf-8"))
eligibility = json.loads((out / "eligibility" / "manifest.json").read_text(encoding="utf-8"))
index_manifest = {}
for line in (out / "index" / "index.manifest.txt").read_text(encoding="utf-8").splitlines():
    if "=" in line:
        key, value = line.split("=", 1)
        index_manifest[key] = value

print("== summary ==")
print(f"parsed docs:        {parsed['counts']['records']}")
print(f"eligibility rules:  {eligibility['counts']['trials_with_criteria']} rule sets, "
      f"{eligibility['counts']['criteria']} criteria (parser {eligibility['parser_version']})")
print(f"index:              doc_count={index_manifest.get('doc_count')} "
      f"term_count={index_manifest.get('term_count')} "
      f"index_version={index_manifest.get('index_version')}")
PY
echo "elapsed:           ${elapsed}s (stages + checksums)"
echo "SHA256SUMS:        $OUT/SHA256SUMS"
echo "verify with:       cd $OUT && sha256sum -c SHA256SUMS"
echo "reproduce: OK"
