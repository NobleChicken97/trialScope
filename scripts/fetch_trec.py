#!/usr/bin/env python3
"""Export the TREC clinical-trial collections from ir_datasets.

Writes, per dataset: queries.jsonl, qrels.tsv and (optionally) docs.jsonl under
data/judged/trec/<slug>/. Queries and qrels are small and always exported; the
document corpora are streamed and only written when --docs is passed, because
they are the large part and not every experiment needs them.

Usage:
    python scripts/fetch_trec.py                 # queries + qrels only
    python scripts/fetch_trec.py --docs          # also stream the corpora
    python scripts/fetch_trec.py --docs --only trec-ct-2021
"""

from __future__ import annotations

import argparse
import json
import pathlib
import shutil
import sys

import ir_datasets

REPO = pathlib.Path(__file__).resolve().parents[1]
OUT = REPO / "data" / "judged" / "trec"

DATASETS = [
    ("trec-ct-2021", "clinicaltrials/2021/trec-ct-2021"),
    ("trec-ct-2022", "clinicaltrials/2021/trec-ct-2022"),
    ("trec-pm-2019", "clinicaltrials/2019/trec-pm-2019"),
    ("trec-pm-2018", "clinicaltrials/2017/trec-pm-2018"),
    ("trec-pm-2017", "clinicaltrials/2017/trec-pm-2017"),
]


def free_gb(path: pathlib.Path) -> float:
    total, _used, free = shutil.disk_usage(path)
    return free / 1024**3


def write_queries(ds, path: pathlib.Path) -> int:
    """Write one JSON object per query.

    Collections differ: the TREC-CT queries carry `text`; the TREC-PM queries
    carry `demographic`/`disease`/`gene` and expose the composed patient
    description as `default_text`. `default_text` is always written so a
    downstream reader never has to know which collection it came from.
    """
    count = 0
    with path.open("w", encoding="utf-8") as fh:
        for q in ds.queries_iter():
            record = {"query_id": str(q.query_id)}
            for field in (
                "text",
                "default_text",
                "title",
                "description",
                "narrative",
                "patient_id",
                "demographic",
                "disease",
                "gene",
            ):
                value = getattr(q, field, None)
                if callable(value):
                    try:
                        value = value()
                    except Exception:  # noqa: BLE001 - a broken accessor is not fatal
                        value = None
                if value:
                    record[field] = value
            fh.write(json.dumps(record, ensure_ascii=False) + "\n")
            count += 1
    return count


def write_qrels(ds, path: pathlib.Path) -> int:
    if not hasattr(ds, "qrels_iter"):
        return 0
    count = 0
    with path.open("w", encoding="utf-8") as fh:
        for r in ds.qrels_iter():
            fh.write(f"{r.query_id}\t{r.doc_id}\t{r.relevance}\n")
            count += 1
    return count


def write_docs(ds, path: pathlib.Path) -> tuple[int, int]:
    count = 0
    with path.open("w", encoding="utf-8") as fh:
        for d in ds.docs_iter():
            record = {"doc_id": str(d.doc_id)}
            for field in (
                "title",
                "text",
                "summary",
                "detailed_description",
                "eligibility",
                "conditions",
                "interventions",
                "study_type",
            ):
                value = getattr(d, field, None)
                if value:
                    record[field] = value
            fh.write(json.dumps(record, ensure_ascii=False) + "\n")
            count += 1
    return count, path.stat().st_size


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--docs", action="store_true", help="also stream the corpora")
    ap.add_argument("--only", default=None, help="one slug, e.g. trec-ct-2021")
    args = ap.parse_args()

    OUT.mkdir(parents=True, exist_ok=True)
    print(f"free space: {free_gb(OUT):.1f} GB")

    failures = []
    for slug, ds_id in DATASETS:
        if args.only and slug != args.only:
            continue
        target = OUT / slug
        target.mkdir(parents=True, exist_ok=True)
        print(f"\n== {slug} ({ds_id})")
        try:
            ds = ir_datasets.load(ds_id)
            q = write_queries(ds, target / "queries.jsonl")
            r = write_qrels(ds, target / "qrels.tsv")
            print(f"   queries={q} qrels={r}")
            if args.docs:
                free = free_gb(OUT)
                if free < 8:
                    print(f"   SKIP docs: only {free:.1f} GB free")
                    failures.append(f"{slug}: low disk")
                    continue
                n, size = write_docs(ds, target / "docs.jsonl")
                print(f"   docs={n} bytes={size}")
        except Exception as exc:  # noqa: BLE001 - report and continue
            print(f"   FAILED: {type(exc).__name__}: {exc}")
            failures.append(f"{slug}: {exc}")

    print("\n== summary")
    print(f"free space after: {free_gb(OUT):.1f} GB")
    if failures:
        print("failures:")
        for f in failures:
            print(f"  - {f}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
