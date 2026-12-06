#!/usr/bin/env bash
# Fetch the ontology sources and build the concept dictionaries (F4).
#
# Downloads the NLM MeSH descriptor XML zip into data/tmp (never extracted:
# the parser streams it out of the archive), builds
# data/ontologies/mesh_terms.tsv.zst (MeSH + ICD-10 names) and
# data/ontologies/rxnorm_terms.tsv.zst (RxNav), then deletes the zip.
#
# Usage: scripts/fetch_ontology.sh [--rxnorm-limit N] [--skip-rxnorm]
# Env: MESH_YEAR (default 2026).
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$(pwd)
MESH_YEAR=${MESH_YEAR:-2026}
ZIP="$ROOT/data/tmp/desc${MESH_YEAR}.zip"
URL="https://nlmpubs.nlm.nih.gov/projects/mesh/MESH_FILES/xmlmesh/desc${MESH_YEAR}.zip"
PYTHON=${PYTHON:-$ROOT/.venv/bin/python}
RXNORM_LIMIT=2000
SKIP_RXNORM=0

while [ $# -gt 0 ]; do
  case "$1" in
    --rxnorm-limit) RXNORM_LIMIT=$2; shift 2 ;;
    --skip-rxnorm) SKIP_RXNORM=1; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

mkdir -p "$ROOT/data/tmp" "$ROOT/data/ontologies"
# Always remove the archive, success or failure: it is a temporary download.
trap 'rm -f "$ZIP"' EXIT

if [ ! -s "$ZIP" ]; then
  echo "downloading $URL"
  curl -fL --retry 3 --retry-delay 2 -o "$ZIP" "$URL"
fi

export PYTHONPATH="$ROOT/python"
"$PYTHON" -m nlp.ontology mesh --zip "$ZIP"

if [ "$SKIP_RXNORM" -eq 0 ]; then
  "$PYTHON" -m nlp.ontology rxnorm --limit "$RXNORM_LIMIT" || \
    echo "rxnorm build failed; keeping the existing artifact if any" >&2
fi

du -sh "$ROOT/data/ontologies"
