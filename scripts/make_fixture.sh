#!/usr/bin/env bash
# make_fixture.sh - build the trimmed judged fixture used by the CI release gates.
#
# Source: data/judged/beir/<collection>.zip (the BEIR distribution fetched by
# scripts/fetch_beir.sh; data/ is not committed, see .gitignore).
# Output: fixtures/judged/<collection>/{corpus.jsonl,queries.jsonl,qrels.tsv}
#         fixtures/judged/manifest.json
#
# Rule (deterministic, documented in docs/benchmarks/ci-fixture.md):
#   * documents: judged-first order - documents referenced by test qrels in
#     corpus order, then the remaining documents in corpus order - truncated
#     to DOCS_PER_COLLECTION (300).
#   * queries: judged queries that keep at least one judgment after the
#     truncation, in queries.jsonl order; nfcorpus keeps all of them,
#     scifact is capped at 50.
#   * qrels: the test qrels filtered to the kept documents and queries.
#   * corpus records keep only _id, title and text (the fields beir_eval
#     reads); queries keep _id and text. JSON is re-serialized with sorted
#     keys and compact separators, so the output is stable across machines.
#
# Rerunnable: overwrites the fixture files in place and touches nothing else.
# Requires python (stdlib only); uses .venv/bin/python when present.

set -eu
LC_ALL=C
export LC_ALL

DOCS_PER_COLLECTION=300
BEIR_DIR=data/judged/beir
OUT_DIR=fixtures/judged
COLLECTIONS='nfcorpus scifact'

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT_DIR"

PYTHON=${PYTHON:-}
if [ -z "$PYTHON" ]; then
  if [ -x .venv/bin/python ]; then
    PYTHON=.venv/bin/python
  else
    PYTHON=python3
  fi
fi
case $PYTHON in
  */*) [ -x "$PYTHON" ] || { printf 'make_fixture: %s is not executable\n' "$PYTHON" >&2; exit 2; } ;;
  *) command -v "$PYTHON" >/dev/null 2>&1 || { printf 'make_fixture: %s not found\n' "$PYTHON" >&2; exit 2; } ;;
esac

missing=''
for name in $COLLECTIONS; do
  [ -f "$BEIR_DIR/$name.zip" ] || missing="$missing $BEIR_DIR/$name.zip"
done
if [ -n "$missing" ]; then
  printf 'make_fixture: missing source zips:%s\n' "$missing" >&2
  printf 'Fetch them with scripts/fetch_beir.sh (data/ is not committed).\n' >&2
  exit 2
fi

mkdir -p "$OUT_DIR"

"$PYTHON" - "$BEIR_DIR" "$OUT_DIR" "$DOCS_PER_COLLECTION" $COLLECTIONS <<'PY'
"""Trim BEIR collections into the small judged fixture (deterministic)."""

import hashlib
import json
import os
import sys
import zipfile
from collections import defaultdict

beir_dir, out_dir, docs_per_collection = sys.argv[1], sys.argv[2], int(sys.argv[3])
collections = sys.argv[4:]
# Query cap per collection: None keeps every judged query that survives.
QUERY_CAPS = {"nfcorpus": None, "scifact": 50}


def read_jsonl(archive, name):
    with archive.open(name) as handle:
        return [json.loads(line) for line in handle if line.strip()]


def read_qrels(archive, name):
    qrels = defaultdict(dict)
    with archive.open(name) as handle:
        for line in handle:
            line = line.decode("utf-8").rstrip("\n")
            if not line.strip() or line.startswith("query-id"):
                continue
            qid, doc_id, grade = line.split("\t")
            qrels[qid][doc_id] = int(float(grade))
    return qrels


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def write_jsonl(path, records):
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        for record in records:
            handle.write(
                json.dumps(record, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
            )
            handle.write("\n")


manifest = {
    "version": 1,
    "source": "BEIR test split (corpus.jsonl, queries.jsonl, qrels/test.tsv)",
    "rule": (
        f"judged-first corpus order truncated to {docs_per_collection} docs; "
        "judged queries keeping >=1 judgment after truncation"
    ),
    "docs_per_collection": docs_per_collection,
    "collections": {},
}

for name in collections:
    zip_path = os.path.join(beir_dir, f"{name}.zip")
    with zipfile.ZipFile(zip_path) as archive:
        corpus = read_jsonl(archive, f"{name}/corpus.jsonl")
        queries = read_jsonl(archive, f"{name}/queries.jsonl")
        qrels = read_qrels(archive, f"{name}/qrels/test.tsv")

    judged_docs = {doc_id for docs in qrels.values() for doc_id in docs}
    ordered = [doc for doc in corpus if doc["_id"] in judged_docs]
    ordered += [doc for doc in corpus if doc["_id"] not in judged_docs]
    kept_docs = ordered[:docs_per_collection]
    kept_doc_ids = {doc["_id"] for doc in kept_docs}

    kept_qrels = {}
    for qid, docs in qrels.items():
        filtered = {doc_id: grade for doc_id, grade in docs.items() if doc_id in kept_doc_ids}
        if filtered:
            kept_qrels[qid] = filtered
    kept_qids = [query["_id"] for query in queries if query["_id"] in kept_qrels]
    cap = QUERY_CAPS.get(name)
    if cap is not None:
        kept_qids = kept_qids[:cap]
    kept_query_ids = set(kept_qids)

    collection_dir = os.path.join(out_dir, name)
    os.makedirs(collection_dir, exist_ok=True)
    corpus_path = os.path.join(collection_dir, "corpus.jsonl")
    queries_path = os.path.join(collection_dir, "queries.jsonl")
    qrels_path = os.path.join(collection_dir, "qrels.tsv")

    write_jsonl(
        corpus_path,
        [
            {"_id": doc["_id"], "title": doc.get("title", ""), "text": doc.get("text", "")}
            for doc in kept_docs
        ],
    )
    write_jsonl(
        queries_path,
        [{"_id": query["_id"], "text": query.get("text", "")} for query in queries
         if query["_id"] in kept_query_ids],
    )
    with open(qrels_path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write("query-id\tcorpus-id\tscore\n")
        for qid in kept_qids:
            for doc_id, grade in kept_qrels[qid].items():
                handle.write(f"{qid}\t{doc_id}\t{grade}\n")

    manifest["collections"][name] = {
        "source_zip": os.path.join(beir_dir, f"{name}.zip"),
        "source_zip_sha256": sha256(zip_path),
        "documents": len(kept_docs),
        "queries": len(kept_qids),
        "judgments": sum(len(kept_qrels[qid]) for qid in kept_qids),
        "files": {
            "corpus.jsonl": sha256(corpus_path),
            "queries.jsonl": sha256(queries_path),
            "qrels.tsv": sha256(qrels_path),
        },
    }
    stats = manifest["collections"][name]
    print(
        f"{name}: {stats['documents']} docs, {stats['queries']} queries, "
        f"{stats['judgments']} judgments"
    )

manifest_path = os.path.join(out_dir, "manifest.json")
with open(manifest_path, "w", encoding="utf-8", newline="\n") as handle:
    json.dump(manifest, handle, ensure_ascii=False, sort_keys=True, indent=2)
    handle.write("\n")
PY

printf 'fixture written to %s (manifest: %s/manifest.json)\n' "$OUT_DIR" "$OUT_DIR"
