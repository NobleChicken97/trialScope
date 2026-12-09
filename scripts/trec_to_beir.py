#!/usr/bin/env python3
"""Convert a fetched TREC collection into the BEIR layout beir_eval expects.

Input (written by scripts/fetch_trec.py):
    data/judged/trec/<name>/queries.jsonl
    data/judged/trec/<name>/qrels.tsv
    data/judged/trec/<name>/docs.jsonl      (only when fetched with --docs)

Output (written next to it under beir/):
    corpus.jsonl     {"_id": ..., "title": ..., "text": ...}
    queries.jsonl    {"_id": ..., "text": ...}
    qrels/test.tsv   query-id, corpus-id, score   (BEIR qrels dialect)

Usage:
    python scripts/trec_to_beir.py --name trec-ct-2021
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys

REPO = pathlib.Path(__file__).resolve().parents[1]
BASE = REPO / "data" / "judged" / "trec"

# Text fields worth indexing, in priority order. TREC CT docs carry title and
# text; TREC PM docs carry title/text/summary variants depending on the year.
TEXT_FIELDS = ("text", "summary", "detailed_description", "eligibility", "conditions")


def query_text(record: dict) -> str:
    """The composed patient description for a query record."""
    for field in ("default_text", "text", "description", "title"):
        value = record.get(field)
        if value:
            return str(value)
    # TREC PM profile shape: demographic + disease + gene.
    parts = [record.get(k) for k in ("demographic", "disease", "gene")]
    return " ".join(p for p in parts if p)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--name", required=True)
    args = ap.parse_args()

    src = BASE / args.name
    dst = src / "beir"
    dst.mkdir(parents=True, exist_ok=True)
    (dst / "qrels").mkdir(exist_ok=True)

    docs_in = src / "docs.jsonl"
    if not docs_in.exists():
        print(f"missing {docs_in}; run scripts/fetch_trec.py --docs --only {args.name}")
        return 1

    n_docs = 0
    with docs_in.open(encoding="utf-8") as fin, (dst / "corpus.jsonl").open(
        "w", encoding="utf-8"
    ) as fout:
        for line in fin:
            rec = json.loads(line)
            body = " ".join(
                str(rec[f]) for f in TEXT_FIELDS if rec.get(f)
            )
            fout.write(
                json.dumps(
                    {
                        "_id": str(rec["doc_id"]),
                        "title": str(rec.get("title") or ""),
                        "text": body,
                    },
                    ensure_ascii=False,
                )
                + "\n"
            )
            n_docs += 1

    n_queries = 0
    with (src / "queries.jsonl").open(encoding="utf-8") as fin, (
        dst / "queries.jsonl"
    ).open("w", encoding="utf-8") as fout:
        for line in fin:
            rec = json.loads(line)
            fout.write(
                json.dumps(
                    {"_id": str(rec["query_id"]), "text": query_text(rec)},
                    ensure_ascii=False,
                )
                + "\n"
            )
            n_queries += 1

    n_qrels = 0
    qrels_in = src / "qrels.tsv"
    if qrels_in.exists():
        with qrels_in.open(encoding="utf-8") as fin, (
            dst / "qrels" / "test.tsv"
        ).open("w", encoding="utf-8") as fout:
            fout.write("query-id\tcorpus-id\tscore\n")
            for line in fin:
                parts = line.rstrip("\n").split("\t")
                if len(parts) != 3:
                    continue
                qid, did, rel = parts
                fout.write(f"{qid}\t{did}\t{rel}\n")
                n_qrels += 1

    print(f"{args.name}: docs={n_docs} queries={n_queries} qrels={n_qrels}")
    print(f"wrote {dst}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
