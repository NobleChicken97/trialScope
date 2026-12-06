"""Shared IO, schema and validation helpers for the labeling tools.

The tools work on the eligibility rule store (``rules.jsonl.zst``, one rule set
per trial, mirroring ``crates/eligibility/src/criterion.rs``) and on a
human-labeled CSV export of individual criteria.

Only the standard library and ``zstandard`` (already a dependency of the
parser CLI) are used.
"""

from __future__ import annotations

import io
import json
from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import Any

import zstandard as zstd

#: Criterion kinds, mirroring ``CriterionKind`` in ``criterion.rs``.
KINDS = (
    "age",
    "sex",
    "condition",
    "stage",
    "prior_treatment",
    "medication",
    "lab_value",
    "performance_status",
    "pregnancy",
    "comorbidity",
    "procedure",
    "lifestyle",
    "consent",
    "other",
)

#: Criterion polarity values, mirroring ``Polarity``.
POLARITIES = ("inclusion", "exclusion")

#: ``label_kind`` values that describe a segmentation error instead of a kind.
SEGMENTATION_DIRECTIVES = ("split", "merge_prev", "merge_next")

#: Keys of the ``Slots`` struct.
SLOT_KEYS = ("conditions", "drugs", "lab", "time_window", "negated")

#: Keys of the ``LabCheck`` struct.
LAB_FIELDS = ("name", "comparator", "threshold", "unit")

#: Lab comparator symbols, mirroring ``LabComparator::symbol``.
COMPARATORS = ("<", "<=", ">", ">=", "=")

#: Parser columns of the export CSV: never edited by the human.
PARSER_COLUMNS = (
    "trial_nct",
    "criterion_id",
    "text",
    "span",
    "parser_kind",
    "parser_polarity",
    "parser_slots_json",
    "confidence",
)

#: Columns the human fills in.
LABEL_COLUMNS = (
    "label_kind",
    "label_polarity",
    "label_slots_json",
    "label_negated",
    "notes",
    "labeler",
)

#: Full export CSV header.
CSV_COLUMNS = PARSER_COLUMNS + LABEL_COLUMNS

RULES_FILE = "rules.jsonl.zst"
EXPORT_FILE = "export.csv"
RELABEL_FILE = "export_relabel.csv"
EXPORT_MANIFEST_FILE = "export_manifest.json"
LABELS_FILE = "labels.jsonl.zst"
LABELS_MANIFEST_FILE = "labels_manifest.json"
REPORT_MD = "report.md"
REPORT_JSON = "report.json"

#: zstd level for every file this package writes; fixed so reruns are identical.
ZSTD_LEVEL = 10


class LabelingError(ValueError):
    """A user-facing problem with the data, the CSV or the labels."""


def canonical_json(value: Any) -> str:
    """Compact, key-sorted JSON: the canonical form used in files and comparisons."""
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def iter_jsonl_zst(path: str | Path) -> Iterator[dict[str, Any]]:
    """Stream JSON objects from a zstd-compressed JSONL file."""
    with open(path, "rb") as raw:
        reader = zstd.ZstdDecompressor().stream_reader(raw)
        with io.TextIOWrapper(reader, encoding="utf-8") as lines:
            for line in lines:
                if line.strip():
                    yield json.loads(line)


def write_jsonl_zst(
    path: str | Path, records: Iterable[dict[str, Any]], level: int = ZSTD_LEVEL
) -> int:
    """Write records as compact JSON lines with deterministic compression.

    Returns the number of uncompressed bytes written.
    """
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = "".join(canonical_json(record) + "\n" for record in records).encode("utf-8")
    compressor = zstd.ZstdCompressor(
        level=level, write_checksum=False, write_content_size=True
    )
    tmp = path.with_name(path.name + ".tmp")
    with open(tmp, "wb") as handle:
        handle.write(compressor.compress(payload))
    tmp.replace(path)
    return len(payload)


def rules_path(input_dir: str | Path) -> Path:
    """Resolve the rules file from a store directory (or a direct file path)."""
    source = Path(input_dir)
    path = source / RULES_FILE if source.is_dir() else source
    if not path.is_file():
        raise LabelingError(f"no {RULES_FILE} at {path}")
    return path


def parse_bool_field(value: str, field: str) -> bool | None:
    """Parse a human boolean cell: empty -> None, otherwise true/false."""
    text = (value or "").strip().casefold()
    if not text:
        return None
    if text in ("true", "yes", "1", "y"):
        return True
    if text in ("false", "no", "0", "n"):
        return False
    raise LabelingError(f"{field}: expected true/false, got {value!r}")


def normalise_slots(slots: dict[str, Any] | None) -> dict[str, Any]:
    """Return a slots object with every key present and well-typed."""
    slots = slots or {}
    lab = slots.get("lab")
    if lab is not None:
        if not isinstance(lab, dict) or not set(LAB_FIELDS) <= set(lab):
            raise LabelingError(f"lab slot must be null or have {', '.join(LAB_FIELDS)}")
        lab = {
            "name": str(lab["name"]),
            "comparator": str(lab["comparator"]),
            "threshold": float(lab["threshold"]),
            "unit": str(lab["unit"]),
        }
    time_window = slots.get("time_window")
    return {
        "conditions": [str(item) for item in slots.get("conditions") or []],
        "drugs": [str(item) for item in slots.get("drugs") or []],
        "lab": lab,
        "time_window": None if time_window is None else str(time_window),
        "negated": bool(slots.get("negated", False)),
    }


def validate_slots_override(value: Any) -> dict[str, Any]:
    """Validate a ``label_slots_json`` override: a partial, well-typed slots object."""
    if not isinstance(value, dict):
        raise LabelingError("slots override must be a JSON object")
    unknown = sorted(set(value) - set(SLOT_KEYS))
    if unknown:
        raise LabelingError(f"unknown slot keys: {', '.join(unknown)}")
    result: dict[str, Any] = {}
    for key, item in value.items():
        if key in ("conditions", "drugs"):
            if not isinstance(item, list) or not all(isinstance(entry, str) for entry in item):
                raise LabelingError(f"{key} must be a list of strings")
            result[key] = item
        elif key == "lab":
            if item is not None:
                if not isinstance(item, dict) or set(item) != set(LAB_FIELDS):
                    raise LabelingError(
                        "lab must be null or an object with " + ", ".join(LAB_FIELDS)
                    )
                if item["comparator"] not in COMPARATORS:
                    raise LabelingError(f"lab comparator must be one of {', '.join(COMPARATORS)}")
                if isinstance(item["threshold"], bool) or not isinstance(
                    item["threshold"], (int, float)
                ):
                    raise LabelingError("lab threshold must be a number")
                if not isinstance(item["name"], str) or not isinstance(item["unit"], str):
                    raise LabelingError("lab name and unit must be strings")
                item = {
                    "name": item["name"],
                    "comparator": item["comparator"],
                    "threshold": float(item["threshold"]),
                    "unit": item["unit"],
                }
            result[key] = item
        elif key == "time_window":
            if item is not None and not isinstance(item, str):
                raise LabelingError("time_window must be a string or null")
            result[key] = item
        elif key == "negated":
            if not isinstance(item, bool):
                raise LabelingError("negated must be true or false")
            result[key] = item
    return result
