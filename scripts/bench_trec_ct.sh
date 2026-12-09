#!/usr/bin/env bash
# Lucene BM25 baseline on TREC Clinical Trials 2021 (BEIR layout).
#
# scripts/bench_lucene.sh only knows the data/judged/beir/<collection> layout,
# so this script does the same three steps for the TREC source directory:
#   convert  BEIR jsonl -> Anserini JsonCollection + TsvInt topics (streamed)
#   index    Lucene BM25 defaults (k1=0.9, b=0.4)
#   search   top-1000, TREC run format
#
# Usage: bash scripts/bench_trec_ct.sh [convert|index|search|all]
#        (default: all)
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$ROOT/data/judged/trec/trec-ct-2021/beir
LUCENE=$ROOT/data/lucene
JAR=$LUCENE/anserini-fatjar.jar
CONV=$LUCENE/converted/trec-ct-2021
INDEX=$LUCENE/trec-ct-2021-index
RUNS=$LUCENE/runs
RUN=${RUN:-$RUNS/trec-ct-2021-bm25.run.tsv}
STAGE=${1:-all}
# Lucene BM25 parameters. Defaults are Anserini's; override to reproduce the
# other row in docs/benchmarks/trec-collections.md, e.g.
#   K1=1.2 B=0.75 RUN=$RUNS/trec-ct-2021-bm25-k1.2-b0.75.run.tsv \
#     bash scripts/bench_trec_ct.sh search
K1=${K1:-0.9}
B=${B:-0.4}

if [ ! -f "$JAR" ]; then
  echo "missing $JAR - download it first (see docs/benchmarks/lucene-baseline.md)" >&2
  exit 1
fi

do_convert() {
  mkdir -p "$CONV/docs" "$RUNS"
  echo "== [trec-ct-2021] converting BEIR -> Anserini JsonCollection / topics =="
  python3 - "$SRC" "$CONV" <<'PY'
import json
import os
import sys

src, out = sys.argv[1], sys.argv[2]

# Documents: {"id": _id, "contents": title + ". " + text}, streamed line by line:
# the corpus is 1.5 GB and must never be materialised in memory.
seen = set()
written = dups = 0
with open(os.path.join(src, "corpus.jsonl"), encoding="utf-8") as f, \
     open(os.path.join(out, "docs", "docs.jsonl"), "w", encoding="utf-8", newline="\n") as w:
    for line in f:
        line = line.strip()
        if not line:
            continue
        d = json.loads(line)
        docid = str(d["_id"])
        if docid in seen:
            dups += 1
            continue
        seen.add(docid)
        title = (d.get("title") or "").strip()
        text = (d.get("text") or "").strip()
        contents = (title + ". " + text) if title and text else (title or text)
        w.write(json.dumps({"id": docid, "contents": contents}, ensure_ascii=False) + "\n")
        written += 1
print(f"  docs: {written} written, {dups} duplicate ids skipped, {len(seen)} unique ids")

# Queries: qid<TAB>text (TsvInt), restricted to qids that appear in qrels/test.tsv
qrels_qids = set()
with open(os.path.join(src, "qrels", "test.tsv"), encoding="utf-8") as f:
    f.readline()  # header: query-id corpus-id score
    for line in f:
        qid = line.split("\t", 1)[0].strip()
        if qid:
            qrels_qids.add(qid)
n_topics = 0
remaining = set(qrels_qids)
with open(os.path.join(src, "queries.jsonl"), encoding="utf-8") as f, \
     open(os.path.join(out, "topics.tsv"), "w", encoding="utf-8", newline="\n") as w:
    for line in f:
        line = line.strip()
        if not line:
            continue
        q = json.loads(line)
        qid = str(q["_id"])
        if qid not in qrels_qids:
            continue
        text = (q.get("text") or "").strip().replace("\t", " ").replace("\n", " ")
        w.write(f"{qid}\t{text}\n")
        n_topics += 1
        remaining.discard(qid)
print(f"  topics: {n_topics} written (qrels qids with no query text: {len(remaining)})")
PY
}

do_index() {
  # -storeRaw is deliberately omitted: it exists so rerankers and PRF can
  # re-read the source document, costs roughly the size of the corpus, and BM25
  # scoring needs none of it.
  echo "== [trec-ct-2021] indexing (JsonCollection, threads 2, no -storeRaw) =="
  rm -rf "$INDEX"
  local t0 t1
  t0=$(date +%s)
  java -cp "$JAR" io.anserini.index.IndexCollection \
    -collection JsonCollection \
    -input "$CONV/docs" \
    -index "$INDEX" \
    -threads 2
  t1=$(date +%s)
  echo "  build time: $((t1 - t0)) s"
  du -sh "$INDEX"
}

do_search() {
  mkdir -p "$RUNS"
  echo "== [trec-ct-2021] searching: BM25 k1=$K1 b=$B, hits=1000 =="
  local t0 t1
  t0=$(date +%s)
  java -cp "$JAR" io.anserini.search.SearchCollection \
    -index "$INDEX" \
    -topics "$CONV/topics.tsv" \
    -topicReader TsvInt \
    -output "$RUN" \
    -bm25 -bm25.k1 "$K1" -bm25.b "$B" \
    -hits 1000 \
    -format trec
  t1=$(date +%s)
  echo "  search time: $((t1 - t0)) s"
  wc -l "$RUN"
  cut -d' ' -f1 "$RUN" | sort -u | wc -l
}

case $STAGE in
  convert) do_convert ;;
  index)   do_index ;;
  search)  do_search ;;
  all)     do_convert; do_index; do_search ;;
  *) echo "usage: $0 [convert|index|search|all]" >&2; exit 2 ;;
esac
