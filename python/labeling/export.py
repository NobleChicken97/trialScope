"""Export a deterministic, pre-annotated labeling sample of parsed criteria.

Samples ``--trials`` trials (fixed seed, sorted trial ids) from the eligibility
rule store and writes one CSV row per criterion. Every parser field is
pre-filled so the human only corrects errors, plus a README with the labeling
protocol and a 10% re-label CSV for the inter-annotator agreement subset.

Usage::

    PYTHONPATH=python .venv/bin/python -m labeling.export \\
        --input data/eligibility/v1 --out data/labeling/v1 --trials 75
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import random
import sys
from collections import Counter
from pathlib import Path
from typing import Any

from labeling.common import (
    CSV_COLUMNS,
    EXPORT_FILE,
    EXPORT_MANIFEST_FILE,
    KINDS,
    LABEL_COLUMNS,
    RELABEL_FILE,
    LabelingError,
    canonical_json,
    iter_jsonl_zst,
    normalise_slots,
    rules_path,
)

DEFAULT_TRIALS = 75
DEFAULT_SEED = 13
DEFAULT_RELABEL_FRACTION = 0.1

#: On-disk export layout version; bump when the file set or formats change.
FORMAT_VERSION = 1


def _sha256_file(path: Path, chunk_size: int = 1 << 20) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(chunk_size), b""):
            digest.update(chunk)
    return digest.hexdigest()


def trial_ids(path: str | Path) -> list[str]:
    """Sorted ids of trials that have at least one criterion."""
    return sorted(
        {
            rule_set["trial_nct"]
            for rule_set in iter_jsonl_zst(path)
            if rule_set.get("trial_nct") and rule_set.get("criteria")
        }
    )


def sample_trials(ids: list[str], count: int, seed: int) -> list[str]:
    """Deterministically sample ``count`` trial ids (sorted input, fixed seed)."""
    ordered = sorted(ids)
    if count >= len(ordered):
        return ordered
    return sorted(random.Random(seed).sample(ordered, count))


def collect_rules(path: str | Path, wanted: set[str]) -> dict[str, list[dict[str, Any]]]:
    """Second pass: keep only the criteria of the sampled trials."""
    rules: dict[str, list[dict[str, Any]]] = {nct: [] for nct in wanted}
    for rule_set in iter_jsonl_zst(path):
        nct = rule_set.get("trial_nct")
        if nct in rules:
            rules[nct].extend(rule_set.get("criteria") or [])
    return rules


def compact_slots(slots: dict[str, Any] | None) -> dict[str, Any]:
    """Slots for display: non-empty fields only, negation always shown."""
    slots = normalise_slots(slots)
    shown: dict[str, Any] = {}
    for key in ("conditions", "drugs"):
        if slots[key]:
            shown[key] = slots[key]
    if slots["lab"] is not None:
        shown["lab"] = slots["lab"]
    if slots["time_window"] is not None:
        shown["time_window"] = slots["time_window"]
    shown["negated"] = slots["negated"]
    return shown


def build_rows(rules: dict[str, list[dict[str, Any]]]) -> list[dict[str, Any]]:
    """One pre-annotated CSV row per criterion, sorted by trial and criterion id."""
    rows: list[dict[str, Any]] = []
    for nct in sorted(rules):
        for criterion in sorted(rules[nct], key=lambda item: int(item["id"])):
            start, end = criterion["span"]
            row: dict[str, Any] = {
                "trial_nct": nct,
                "criterion_id": int(criterion["id"]),
                "text": criterion["text"],
                "span": f"{start}:{end}",
                "parser_kind": criterion["kind"],
                "parser_polarity": criterion["polarity"],
                "parser_slots_json": canonical_json(compact_slots(criterion["slots"])),
                "confidence": f"{float(criterion['confidence']):g}",
            }
            row.update({column: "" for column in LABEL_COLUMNS})
            rows.append(row)
    return rows


def relabel_indices(row_count: int, fraction: float, seed: int) -> list[int]:
    """Deterministic indexes of the rows selected for double labeling."""
    if row_count == 0 or fraction <= 0:
        return []
    count = min(row_count, max(1, round(row_count * fraction)))
    return sorted(random.Random(seed + 1).sample(range(row_count), count))


def write_csv(path: str | Path, rows: list[dict[str, Any]]) -> None:
    """Write the export CSV with LF line endings (Excel-safe UTF-8, quoted text)."""
    with open(path, "w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=CSV_COLUMNS, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def render_readme(manifest: dict[str, Any]) -> str:
    """The labeling protocol shipped next to the CSV."""
    trials = manifest["trials_sampled"]
    rows = manifest["rows"]
    relabel = manifest["relabel_rows"]
    seed = manifest["seed"]
    return f"""# Eligibility labeling, v1

Pre-annotated sample: **{rows} criteria from {trials} trials** (seed {seed}),
exported from `data/eligibility/v1/rules.jsonl.zst` by `python/labeling/export.py`.

Each row is one criterion exactly as the rule parser produced it. Your job is
to **correct errors**, not to redo the annotation from scratch: a blank field
means "the parser is right".

## Files

- `export.csv` - every sampled criterion, with empty label columns.
- `export_relabel.csv` - {relabel} rows (10%) of the same sample, for a second
  labeler. Fill it with a **different `labeler` name** so agreement can be
  measured.

## Column by column

Parser columns (`trial_nct` ... `confidence`) are read-only. Do not edit,
reorder, add or delete rows: the importer matches rows by
`(trial_nct, criterion_id)`.

Fill in only these columns:

| column | leave blank when | otherwise |
|---|---|---|
| `label_kind` | parser kind is right | one of: {", ".join(KINDS)} |
| `label_polarity` | parser polarity is right | `inclusion` or `exclusion` |
| `label_slots_json` | parser slots are right | JSON object with only the keys to override |
| `label_negated` | parser negation is right | `true` or `false` |
| `notes` | always optional | free text, never scored |
| `labeler` | never - a row without a labeler is not counted as labeled | your name or initials |

### Segmentation errors go in `label_kind`

A criterion boundary can be wrong as well as the type. Use one of these
directives instead of a kind:

- `split` - this row actually contains two or more criteria;
- `merge_prev` - this row is a fragment of the previous row (same trial);
- `merge_next` - this row is a fragment of the next row.

Rows with a directive count as segmentation errors and are skipped by the
type/slot/negation metrics.

### Slot overrides

`label_slots_json` is a partial override applied on top of the parser slots,
so write only what changes. Allowed keys: `conditions` (list of strings),
`drugs` (list of strings), `lab` (`null` or
`{{"name": ..., "comparator": ..., "threshold": ..., "unit": ...}}` with
comparator one of `<`, `<=`, `>`, `>=`, `=`), `time_window` (string or
`null`), `negated` (true/false). Examples:

- `{{"conditions": ["psoriasis"]}}` - replace the condition list.
- `{{"lab": null}}` - the parser invented a lab check.
- `{{"time_window": "within 6 months"}}` - the parser missed a window.

`label_negated` overrides `slots.negated`; use it for negation errors.

## Agreement subset

10% of rows are copied to `export_relabel.csv`. A second labeler fills that
file independently (same rules, different `labeler` name); `import_labels.py`
then reports Cohen's kappa per field on the double-labeled rows. Label the
main file first, then the subset, so the second pass cannot peek.

## Commands

```sh
# once, from the repository root
PYTHONPATH=python .venv/bin/python -m labeling.export \\
    --input data/eligibility/v1 --out data/labeling/v1 --trials 75

# after labeling (repeat for export_relabel.csv with the second labeler)
PYTHONPATH=python .venv/bin/python -m labeling.import_labels \\
    --csv data/labeling/v1/export.csv --out data/labeling/v1

# score the parser once labels exist
PYTHONPATH=python .venv/bin/python -m labeling.evaluate \\
    --labels data/labeling/v1/labels.jsonl.zst \\
    --rules data/eligibility/v1/rules.jsonl.zst --out data/labeling/v1
```

`import_labels.py` rejects unknown kinds, unknown slot keys, malformed JSON,
duplicate `(trial, criterion, labeler)` rows and rows that were never
exported. Save the CSV as UTF-8 (Excel is fine; keep the header intact).
"""


def write_export(
    input_dir: str | Path,
    out_dir: str | Path,
    trials: int = DEFAULT_TRIALS,
    seed: int = DEFAULT_SEED,
    relabel_fraction: float = DEFAULT_RELABEL_FRACTION,
) -> dict[str, Any]:
    """Sample trials, write the CSVs, the README and the manifest; return the manifest."""
    if trials <= 0:
        raise LabelingError("--trials must be positive")
    if not 0 <= relabel_fraction <= 1:
        raise LabelingError("--relabel-fraction must be in [0, 1]")
    source = rules_path(input_dir)
    ids = trial_ids(source)
    if not ids:
        raise LabelingError(f"{source} contains no trials with criteria")
    sampled = sample_trials(ids, trials, seed)
    rules = collect_rules(source, set(sampled))
    rows = build_rows(rules)
    if not rows:
        raise LabelingError("the sampled trials produced no criteria rows")
    indexes = relabel_indices(len(rows), relabel_fraction, seed)

    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    write_csv(out / EXPORT_FILE, rows)
    write_csv(out / RELABEL_FILE, [rows[index] for index in indexes])

    kind_counts = Counter(row["parser_kind"] for row in rows)
    polarity_counts = Counter(row["parser_polarity"] for row in rows)
    confidence_counts = Counter(row["confidence"] for row in rows)
    manifest: dict[str, Any] = {
        "format_version": FORMAT_VERSION,
        "seed": seed,
        "trials_requested": trials,
        "trials_available": len(ids),
        "trials_sampled": len(sampled),
        "rows": len(rows),
        "relabel_rows": len(indexes),
        "relabel_fraction": relabel_fraction,
        "exported_keys": [f"{row['trial_nct']}:{row['criterion_id']}" for row in rows],
        "relabel_keys": [
            f"{rows[index]['trial_nct']}:{rows[index]['criterion_id']}" for index in indexes
        ],
        "kind_counts": dict(sorted(kind_counts.items())),
        "polarity_counts": dict(sorted(polarity_counts.items())),
        "confidence_counts": dict(sorted(confidence_counts.items())),
        "source": {
            "rules_file": str(source),
            "sha256": _sha256_file(source),
            "bytes": source.stat().st_size,
        },
    }
    (out / EXPORT_MANIFEST_FILE).write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (out / "README.md").write_text(render_readme(manifest), encoding="utf-8")
    return manifest


def main(argv: list[str] | None = None) -> int:
    """CLI entry point."""
    parser = argparse.ArgumentParser(
        description="Export a deterministic labeling sample of parsed criteria."
    )
    parser.add_argument("--input", default="data/eligibility/v1", help="rule store directory")
    parser.add_argument("--out", default="data/labeling/v1", help="export directory")
    parser.add_argument("--trials", type=int, default=DEFAULT_TRIALS, help="trials to sample")
    parser.add_argument("--seed", type=int, default=DEFAULT_SEED, help="sampling seed")
    parser.add_argument(
        "--relabel-fraction",
        type=float,
        default=DEFAULT_RELABEL_FRACTION,
        help="fraction of rows copied to the double-labeling CSV",
    )
    args = parser.parse_args(argv)
    try:
        manifest = write_export(
            args.input, args.out, args.trials, args.seed, args.relabel_fraction
        )
    except LabelingError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    print(
        f"exported {manifest['rows']} criteria from {manifest['trials_sampled']} trials "
        f"({manifest['relabel_rows']} rows for re-labeling) to {args.out}"
    )
    for kind, count in manifest["kind_counts"].items():
        print(f"  {kind:20s} {count:6d}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
