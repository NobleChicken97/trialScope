#!/usr/bin/env bash
# Fetch the BEIR judged collections used for evaluation (CP2).
# nfcorpus, scifact, trec-covid - biomedical / scientific collections.
set -euo pipefail
DEST="${DEST:-data/judged/beir}"
BASE="https://public.ukp.informatik.tu-darmstadt.de/thakur/BEIR/datasets"
mkdir -p "$DEST"
for name in nfcorpus scifact trec-covid; do
  if [[ -f "$DEST/$name.zip" ]]; then
    echo "exists: $DEST/$name.zip"
  else
    echo "downloading $name"
    curl -fSL --retry 3 --retry-delay 5 -o "$DEST/$name.zip.part" "$BASE/$name.zip"
    mv "$DEST/$name.zip.part" "$DEST/$name.zip"
  fi
done
ls -la "$DEST"
