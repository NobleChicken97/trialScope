#!/bin/bash
# Evaluate TrialScope on a TREC clinical-trial collection, with significance.
#
# Usage: scripts/bench_trec.sh trec-ct-2021 [--significance]
#
# Converts the fetched collection to the BEIR layout, runs beir_eval, then
# scores the run with the eval CLI (optionally with paired-bootstrap CIs).
set -euo pipefail
cd "$(dirname "$0")/.."

NAME="${1:?usage: bench_trec.sh <collection> [--significance]}"
SIG="${2:-}"

SRC="data/judged/trec/$NAME"
BEIR="$SRC/beir"
RUN="target/bench/runs/$NAME.run"

if [ ! -f "$SRC/docs.jsonl" ]; then
  echo "missing $SRC/docs.jsonl"
  echo "run: .venv/bin/python scripts/fetch_trec.py --docs --only $NAME"
  exit 1
fi

echo "== convert $NAME to BEIR layout"
.venv/bin/python scripts/trec_to_beir.py --name "$NAME"

echo "== build beir_eval"
cargo build --release -p browspriv-tools --bin beir_eval 2>&1 | tail -1

mkdir -p target/bench/runs

echo "== run $NAME (Porter, BM25)"
./target/release/beir_eval \
  --corpus "$BEIR/corpus.jsonl" \
  --queries "$BEIR/queries.jsonl" \
  --out "$RUN" \
  --analysis porter \
  --hits 1000

echo "== score"
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run "$RUN" \
  --qrels "$BEIR/qrels/test.tsv" \
  --metrics ndcg@10,ndcg@100,mrr@10,recall@100

if [ "$SIG" = "--significance" ]; then
  echo "== significance (needs a baseline run: --baseline)"
  PYTHONPATH=python .venv/bin/python -m eval.cli \
    --run "$RUN" \
    --qrels "$BEIR/qrels/test.tsv" \
    --metrics ndcg@10 \
    --significance
fi

echo "run file: $RUN"
