"""Readers for TREC run files, TREC qrels and BEIR qrels TSV.

Pure stdlib. All readers return plain dictionaries:

* run   -> {query_id: {doc_id: score}}
* qrels -> {query_id: {doc_id: grade}}

Blank and malformed lines are skipped. Duplicate (query, doc) pairs are
merged: a run keeps the highest score, qrels sum the grades (the same
treatment as trec_eval and scripts/eval_ndcg.py).
"""

from __future__ import annotations

from pathlib import Path

Run = dict[str, dict[str, float]]
Qrels = dict[str, dict[str, int]]


def load_trec_run(path: str | Path) -> Run:
    """Read a TREC run file: ``qid Q0 docid rank score tag``."""
    run: Run = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            parts = line.split()
            if len(parts) < 5:
                continue
            qid, doc_id, score = parts[0], parts[2], parts[4]
            try:
                value = float(score)
            except ValueError:
                continue
            docs = run.setdefault(qid, {})
            if doc_id not in docs or value > docs[doc_id]:
                docs[doc_id] = value
    return run


def load_trec_qrels(path: str | Path) -> Qrels:
    """Read TREC qrels: ``qid iter docid grade``."""
    qrels: Qrels = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            parts = line.split()
            if len(parts) < 4:
                continue
            qid, doc_id, grade = parts[0], parts[2], parts[3]
            try:
                value = int(grade)
            except ValueError:
                continue
            docs = qrels.setdefault(qid, {})
            docs[doc_id] = docs.get(doc_id, 0) + value
    return qrels


def load_beir_qrels(path: str | Path) -> Qrels:
    """Read BEIR qrels TSV: ``query-id<TAB>corpus-id<TAB>score`` (header optional)."""
    qrels: Qrels = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            line = line.rstrip("\n")
            if not line.strip() or line.startswith("query-id"):
                continue
            parts = line.split("\t")
            if len(parts) < 3:
                continue
            qid, doc_id, grade = parts[0], parts[1], parts[2]
            try:
                value = int(float(grade))
            except ValueError:
                continue
            docs = qrels.setdefault(qid, {})
            docs[doc_id] = docs.get(doc_id, 0) + value
    return qrels


def load_qrels(path: str | Path) -> Qrels:
    """Read either qrels format, auto-detected from the first non-blank line.

    A ``query-id`` header or a tab-separated line means BEIR TSV; anything
    else is treated as TREC qrels.
    """
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue
            if line.startswith("query-id") or "\t" in line:
                return load_beir_qrels(path)
            break
    return load_trec_qrels(path)
