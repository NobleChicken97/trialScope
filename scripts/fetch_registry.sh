#!/usr/bin/env bash
# Fetch and pin the ClinicalTrials.gov bulk snapshot.
# Usage: scripts/fetch_registry.sh [YYYY-MM-DD]
# The API serves the CURRENT registry, so re-downloading later can produce
# different bytes. The checksum file pins what this project actually used.
set -euo pipefail
SNAPSHOT_DATE="${1:-2026-12-06}"
OUT_DIR="${OUT_DIR:-data/raw}"
URL="https://clinicaltrials.gov/api/v2/studies/download?format=json.zip"
mkdir -p "$OUT_DIR"
OUT="$OUT_DIR/ctg-studies-$SNAPSHOT_DATE.json.zip"
if [[ -f "$OUT" ]]; then
  echo "already exists: $OUT (delete it to re-download)"
else
  echo "downloading $URL -> $OUT"
  curl -fSL --retry 3 --retry-delay 5 -o "$OUT.part" "$URL"
  mv "$OUT.part" "$OUT"
fi
sha256sum "$OUT" | tee "$OUT.sha256"
echo "snapshot_date=$SNAPSHOT_DATE"
echo "source=$URL"
