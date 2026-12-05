#!/usr/bin/env python3
"""nDCG@10 for a TREC run file against TREC or BEIR qrels. Pure stdlib, no deps.

Usage:
    python3 scripts/eval_ndcg.py <run.tsv> <qrels> [--k K] [-v]

run.tsv  : TREC run format, e.g. "qid Q0 docid rank score tag" (Anserini output).
qrels    : either TREC qrels ("qid 0 docid grade") or BEIR qrels/test.tsv
           ("query-id\tcorpus-id\tscore", header line optional).

Gain is the raw relevance grade; discount is log2(rank + 1) with rank starting
at 1. Queries that appear in qrels but not in the run count as 0, matching the
BEIR evaluation convention.
"""
import argparse
import math
from collections import defaultdict


def load_qrels(path):
    rel = defaultdict(dict)
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line or line.startswith("query-id"):
                continue
            if "\t" in line:
                parts = line.split("\t")
                if len(parts) < 3:
                    continue
                qid, docid, grade = parts[0], parts[1], parts[2]
            else:
                parts = line.split()
                if len(parts) < 4:
                    continue
                qid, docid, grade = parts[0], parts[2], parts[3]
            rel[qid][docid] = rel[qid].get(docid, 0.0) + float(grade)
    return rel


def load_run(path, k):
    ranked = defaultdict(list)
    with open(path, encoding="utf-8") as f:
        for line in f:
            parts = line.split()
            if len(parts) < 5:
                continue
            qid, docid, rank, score = parts[0], parts[2], int(parts[3]), float(parts[4])
            ranked[qid].append((rank, -score, docid))
    top = {}
    for qid, rows in ranked.items():
        rows.sort()
        top[qid] = [docid for _, _, docid in rows[:k]]
    return top


def ndcg_at_k(ranked_docs, grades, k):
    dcg = 0.0
    for i, docid in enumerate(ranked_docs[:k]):
        dcg += grades.get(docid, 0.0) / math.log2(i + 2)
    ideal = sorted(grades.values(), reverse=True)[:k]
    idcg = sum(g / math.log2(i + 2) for i, g in enumerate(ideal))
    return dcg / idcg if idcg > 0 else 0.0


def main():
    ap = argparse.ArgumentParser(description="nDCG@k for a TREC run vs qrels")
    ap.add_argument("run")
    ap.add_argument("qrels")
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()

    rel = load_qrels(args.qrels)
    run = load_run(args.run, args.k)

    scores = []
    with_results = 0
    for qid in sorted(rel):
        docs = run.get(qid, [])
        if docs:
            with_results += 1
        score = ndcg_at_k(docs, rel[qid], args.k)
        scores.append(score)
        if args.verbose:
            print(f"  {qid}\t{score:.4f}")

    mean = sum(scores) / len(scores) if scores else 0.0
    print(
        f"nDCG@{args.k} = {mean:.4f} "
        f"(queries in qrels: {len(scores)}, with run results: {with_results})"
    )


if __name__ == "__main__":
    main()
