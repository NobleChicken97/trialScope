"""Validate a completed labeling CSV, merge it into the label store and report agreement.

The CSV is the one produced by :mod:`labeling.export` (``export.csv`` or
``export_relabel.csv``). Every row is validated: known criterion kind or
segmentation directive, known polarity, well-typed slot override, boolean
negation, unique ``(trial, criterion, labeler)`` key, and - when the export
files are present next to the store - a criterion that was actually exported.

Labels are merged by key into ``labels.jsonl.zst`` (re-importing a row replaces
the earlier label from the same labeler) and Cohen's kappa is computed per
field over double-labeled rows.

Usage::

    PYTHONPATH=python .venv/bin/python -m labeling.import_labels \\
        --csv data/labeling/v1/export.csv --out data/labeling/v1
"""

from __future__ import annotations

import argparse
import csv
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from labeling.common import (
    CSV_COLUMNS,
    EXPORT_FILE,
    EXPORT_MANIFEST_FILE,
    KINDS,
    LABEL_COLUMNS,
    LABELS_FILE,
    LABELS_MANIFEST_FILE,
    POLARITIES,
    RELABEL_FILE,
    SEGMENTATION_DIRECTIVES,
    LabelingError,
    canonical_json,
    iter_jsonl_zst,
    parse_bool_field,
    validate_slots_override,
    write_jsonl_zst,
)

#: Label fields compared for agreement (raw annotation, blank = accepted parser).
KAPPA_FIELDS = ("kind", "polarity", "negated", "slots")


def read_csv_rows(path: str | Path) -> list[dict[str, str]]:
    """Read the labeling CSV, tolerating a UTF-8 BOM and extra columns."""
    with open(path, encoding="utf-8-sig", newline="") as handle:
        reader = csv.DictReader(handle)
        fieldnames = reader.fieldnames or []
        missing = [column for column in CSV_COLUMNS if column not in fieldnames]
        if missing:
            raise LabelingError(f"CSV is missing columns: {', '.join(missing)}")
        return [dict(row) for row in reader]


def export_keys(out_dir: str | Path) -> tuple[set[tuple[str, int]] | None, set[tuple[str, int]]]:
    """Keys of the exported sample (None when nothing was exported) and of the re-label subset.

    The export manifest is authoritative when present: validating against the
    CSV being edited would be circular.
    """
    out = Path(out_dir)
    manifest_path = out / EXPORT_MANIFEST_FILE
    if manifest_path.is_file():
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        main = {_parse_key(key) for key in manifest.get("exported_keys", [])}
        relabel = {_parse_key(key) for key in manifest.get("relabel_keys", [])}
        return (main or None), relabel
    main = None
    relabel = set()
    for name, target in ((EXPORT_FILE, "main"), (RELABEL_FILE, "relabel")):
        path = out / name
        if not path.is_file():
            continue
        keys = {(row["trial_nct"].strip(), int(row["criterion_id"])) for row in read_csv_rows(path)}
        if target == "main":
            main = keys
        else:
            relabel = keys
    return main, relabel


def _parse_key(key: str) -> tuple[str, int]:
    trial_nct, _, criterion_id = key.rpartition(":")
    return trial_nct, int(criterion_id)


def _validate_row(
    raw: dict[str, str], allowed: set[tuple[str, int]] | None
) -> dict[str, Any] | None:
    """Validate one CSV row; None means "not labeled yet" (empty labeler and labels)."""
    trial_nct = (raw.get("trial_nct") or "").strip()
    if not trial_nct:
        raise LabelingError("trial_nct is empty")
    try:
        criterion_id = int((raw.get("criterion_id") or "").strip())
    except ValueError:
        raise LabelingError(
            f"criterion_id is not an integer: {raw.get('criterion_id')!r}"
        ) from None
    if criterion_id < 0:
        raise LabelingError("criterion_id must be >= 0")

    labeler = (raw.get("labeler") or "").strip()
    label_texts = {column: (raw.get(column) or "").strip() for column in LABEL_COLUMNS}
    has_labels = any(value for column, value in label_texts.items() if column != "labeler")
    if not labeler:
        if has_labels:
            raise LabelingError("label content without a labeler")
        return None

    kind = label_texts["label_kind"].casefold()
    if kind and kind not in KINDS and kind not in SEGMENTATION_DIRECTIVES:
        raise LabelingError(f"unknown label_kind: {kind!r}")
    polarity = label_texts["label_polarity"].casefold()
    if polarity and polarity not in POLARITIES:
        raise LabelingError(f"unknown label_polarity: {polarity!r}")

    slots = None
    if label_texts["label_slots_json"]:
        try:
            parsed = json.loads(label_texts["label_slots_json"])
        except json.JSONDecodeError as error:
            raise LabelingError(f"label_slots_json is not valid JSON: {error}") from None
        slots = validate_slots_override(parsed)

    negated = parse_bool_field(label_texts["label_negated"], "label_negated")

    if allowed is not None and (trial_nct, criterion_id) not in allowed:
        raise LabelingError(f"({trial_nct}, {criterion_id}) was not exported for labeling")

    return {
        "trial_nct": trial_nct,
        "criterion_id": criterion_id,
        "labeler": labeler,
        "kind": kind or None,
        "polarity": polarity or None,
        "slots": slots,
        "negated": negated,
        "notes": label_texts["notes"],
    }


def validate_rows(
    raw_rows: list[dict[str, str]], allowed: set[tuple[str, int]] | None = None
) -> list[dict[str, Any]]:
    """Validate every row and return the labeled records; raise with all errors at once."""
    records: list[dict[str, Any]] = []
    errors: list[str] = []
    seen: set[tuple[str, int, str]] = set()
    for index, raw in enumerate(raw_rows, start=2):  # header is line 1
        try:
            record = _validate_row(raw, allowed)
        except LabelingError as error:
            errors.append(f"row {index}: {error}")
            continue
        if record is None:
            continue
        key = (record["trial_nct"], record["criterion_id"], record["labeler"])
        if key in seen:
            errors.append(f"row {index}: duplicate label for {key}")
            continue
        seen.add(key)
        records.append(record)
    if errors:
        shown = "\n".join(errors[:50])
        more = "" if len(errors) <= 50 else f"\n... and {len(errors) - 50} more"
        raise LabelingError(f"invalid labels:\n{shown}{more}")
    return records


def load_labels(path: str | Path) -> list[dict[str, Any]]:
    """Read the label store; an absent file is an empty store."""
    path = Path(path)
    return list(iter_jsonl_zst(path)) if path.is_file() else []


def merge_labels(
    existing: list[dict[str, Any]], incoming: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    """Merge by ``(trial_nct, criterion_id, labeler)``; the newest import wins."""
    merged = {
        (record["trial_nct"], record["criterion_id"], record["labeler"]): record
        for record in existing
    }
    for record in incoming:
        merged[(record["trial_nct"], record["criterion_id"], record["labeler"])] = record
    return [merged[key] for key in sorted(merged)]


def cohens_kappa(left: list[str], right: list[str]) -> float | None:
    """Cohen's kappa for two equal-length categorical ratings.

    Returns None for no items. When both raters used one identical category the
    kappa is mathematically undefined (expected agreement 1); it is reported as
    1.0 by convention.
    """
    if len(left) != len(right):
        raise ValueError("rating lists differ in length")
    total = len(left)
    if total == 0:
        return None
    observed = sum(1 for a, b in zip(left, right, strict=True) if a == b) / total
    left_counts = Counter(left)
    right_counts = Counter(right)
    expected = sum(
        (left_counts[category] / total) * (right_counts[category] / total)
        for category in set(left_counts) | set(right_counts)
    )
    if expected >= 1.0:
        return 1.0 if observed >= 1.0 else 0.0
    return (observed - expected) / (1 - expected)


def _field_value(record: dict[str, Any], field: str) -> str:
    if field == "slots":
        return "" if record.get("slots") is None else canonical_json(record["slots"])
    value = record.get(field)
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    return str(value)


def agreement(labels: list[dict[str, Any]]) -> dict[str, dict[str, Any]]:
    """Pairwise Cohen's kappa per field over rows labeled by two or more people."""
    by_key: dict[tuple[str, int], list[dict[str, Any]]] = defaultdict(list)
    for record in labels:
        by_key[(record["trial_nct"], record["criterion_id"])].append(record)
    double = [rows for rows in by_key.values() if len({row["labeler"] for row in rows}) >= 2]

    result: dict[str, dict[str, Any]] = {}
    for field in KAPPA_FIELDS:
        left: list[str] = []
        right: list[str] = []
        for rows in double:
            ordered = sorted(rows, key=lambda row: row["labeler"])
            for first in range(len(ordered)):
                for second in range(first + 1, len(ordered)):
                    left.append(_field_value(ordered[first], field))
                    right.append(_field_value(ordered[second], field))
        kappa = cohens_kappa(left, right)
        matches = sum(1 for a, b in zip(left, right, strict=True) if a == b)
        result[field] = {
            "pairs": len(left),
            "agreement": None if not left else matches / len(left),
            "kappa": kappa,
        }
    return result


def import_csv(csv_path: str | Path, out_dir: str | Path) -> dict[str, Any]:
    """Validate ``csv_path``, merge it into the store and write the labels manifest."""
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    allowed, relabel_keys = export_keys(out)
    records = validate_rows(read_csv_rows(csv_path), allowed)
    if not records:
        raise LabelingError("no labeled rows in the CSV (fill 'labeler' on the rows you reviewed)")

    labels_path = out / LABELS_FILE
    merged = merge_labels(load_labels(labels_path), records)
    write_jsonl_zst(labels_path, merged)

    labeled_keys = {(record["trial_nct"], record["criterion_id"]) for record in merged}
    relabel_labeled = labeled_keys & relabel_keys
    labelers_by_key: dict[tuple[str, int], set[str]] = defaultdict(set)
    for record in merged:
        labelers_by_key[(record["trial_nct"], record["criterion_id"])].add(record["labeler"])
    summary: dict[str, Any] = {
        "imported": len(records),
        "labels_total": len(merged),
        "distinct_criteria_labeled": len(labeled_keys),
        "exported_rows": None if allowed is None else len(allowed),
        "coverage": None if allowed is None else len(labeled_keys & allowed) / len(allowed),
        "relabel_rows": len(relabel_keys),
        "relabel_labeled": len(relabel_labeled),
        "double_labeled_rows": sum(
            1 for names in labelers_by_key.values() if len(names) >= 2
        ),
        "labelers": dict(sorted(Counter(record["labeler"] for record in merged).items())),
        "kappa": agreement(merged),
    }
    (out / LABELS_MANIFEST_FILE).write_text(
        json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return summary


def render_summary(summary: dict[str, Any]) -> str:
    """Human-readable multi-line summary of an import."""
    lines = [
        f"imported {summary['imported']} labels; store now has {summary['labels_total']} "
        f"labels over {summary['distinct_criteria_labeled']} criteria"
    ]
    if summary["coverage"] is not None:
        lines.append(
            f"coverage: {summary['distinct_criteria_labeled']}/{summary['exported_rows']} "
            f"exported rows ({summary['coverage']:.1%})"
        )
    if summary["relabel_rows"]:
        lines.append(
            f"double labeling: {summary['relabel_labeled']}/{summary['relabel_rows']} "
            f"re-label rows have a second labeler"
        )
    lines.append(f"labelers: {summary['labelers']}")
    for field, stats in summary["kappa"].items():
        kappa = stats["kappa"]
        if kappa is None:
            lines.append(f"kappa {field:8s}: n/a (no double-labeled pairs)")
        else:
            lines.append(
                f"kappa {field:8s}: {kappa:+.3f} (agreement {stats['agreement']:.1%}, "
                f"{stats['pairs']} pairs)"
            )
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    parser = argparse.ArgumentParser(
        description="Validate a labeling CSV and merge it into labels.jsonl.zst."
    )
    parser.add_argument("--csv", required=True, help="completed export.csv or export_relabel.csv")
    parser.add_argument("--out", default="data/labeling/v1", help="label store directory")
    args = parser.parse_args(argv)
    try:
        summary = import_csv(args.csv, args.out)
    except (LabelingError, FileNotFoundError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    print(render_summary(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
