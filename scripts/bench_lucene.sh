#!/usr/bin/env bash
# Lucene BM25 baselines on the BEIR judged collections (browsPriv / trialscope).
#
# Uses the Anserini fat jar directly instead of Pyserini: the jar is Lucene + BM25
# and avoids pulling torch/transformers. See docs/benchmarks/lucene-baseline.md.
#
# Usage:  bash scripts/bench_lucene.sh [collection ...]
#         (default: nfcorpus scifact)
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
BEIR=$ROOT/data/judged/beir
LUCENE=$ROOT/data/lucene
JAR=$LUCENE/anserini-fatjar.jar
CONV=$LUCENE/converted
RUNS=$LUCENE/runs
COLLECTIONS=${*:-"nfcorpus scifact"}

if [ ! -f "$JAR" ]; then
  echo "missing $JAR - download it first (see docs/benchmarks/lucene-baseline.md)" >&2
  exit 1
fi

mkdir -p "$CONV" "$RUNS"

for name in $COLLECTIONS; do
  src=$BEIR/$name
  if [ ! -f "$src/corpus.jsonl" ]; then
    if [ -f "$src.zip" ]; then
      echo "== [$name] unzipping $src.zip =="
      ( command -v unzip >/dev/null && unzip -q "$src.zip" -d "$src" ) || python3 -m zipfile -e "$src.zip" "$src"
      # BEIR zips nest one directory level; flatten it
      if [ -d "$src/$name" ]; then
        shopt -s dotglob
        mv "$src/$name"/* "$src"/
        rmdir "$src/$name"
      fi
    else
      echo "missing $src/corpus.jsonl (and no $src.zip) - skipping $name" >&2
      continue
    fi
  fi

  out=$CONV/$name
  mkdir -p "$out/docs"

  echo "== [$name] converting BEIR -> Anserini JsonCollection / topics / TREC qrels =="
  python3 - "$src" "$out" <<'PY'
import json
import os
import sys

src, out = sys.argv[1], sys.argv[2]

# Documents: {"id": _id, "contents": title + ". " + text}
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
print(f"  docs: {written} written, {dups} duplicate ids skipped")

# Queries: qid<TAB>text, restricted to qids that appear in qrels/test.tsv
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
print(f"  topics: {n_topics} written (queries with qrels and no query text: {len(remaining)})")

# Qrels: TREC format "qid 0 docid grade"
n_qrels = 0
with open(os.path.join(src, "qrels", "test.tsv"), encoding="utf-8") as f, \
     open(os.path.join(out, "qrels.trec"), "w", encoding="utf-8", newline="\n") as w:
    f.readline()
    for line in f:
        parts = line.rstrip("\n").split("\t")
        if len(parts) < 3:
            continue
        qid, docid, grade = parts[0], parts[1], parts[2]
        w.write(f"{qid} 0 {docid} {grade}\n")
        n_qrels += 1
print(f"  qrels: {n_qrels} judgments")
PY

  # TsvInt needs integer qids; nfcorpus uses string qids such as PLAIN-2.
  case $name in
    nfcorpus) reader=TsvString ;;
    *)        reader=TsvInt ;;
  esac

  echo "== [$name] indexing =="
  rm -rf "$LUCENE/$name-index"
  java -cp "$JAR" io.anserini.index.IndexCollection \
    -collection JsonCollection \
    -input "$out/docs" \
    -index "$LUCENE/$name-index" \
    -threads 2 \
    -storeRaw

  echo "== [$name] searching: BM25 (Anserini defaults k1=0.9 b=0.4), hits=1000 =="
  java -cp "$JAR" io.anserini.search.SearchCollection \
    -index "$LUCENE/$name-index" \
    -topics "$out/topics.tsv" \
    -topicReader "$reader" \
    -output "$RUNS/$name-bm25.run.tsv" \
    -bm25 \
    -hits 1000

  echo "== [$name] nDCG@10 =="
  python3 "$ROOT/scripts/eval_ndcg.py" "$RUNS/$name-bm25.run.tsv" "$out/qrels.trec"

  echo "== [$name] index size =="
  du -sh "$LUCENE/$name-index"
done
