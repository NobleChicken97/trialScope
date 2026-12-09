#!/usr/bin/env bash
# Regenerate the committed release-gate fixtures from the local data stores.
#
# Inputs (gitignored, present in a full development checkout):
#   data/parsed/v1/docs.jsonl.zst      normalized trial store
#   data/labeling/v1/labels.jsonl.zst  pre-annotated eligibility corrections
#
# Outputs (committed, small):
#   fixtures/store/      docs.jsonl.zst, nct_index.json.zst, stats.json,
#                        manifest.json - the first 2,000 source records plus
#                        every record referenced by the labels
#   fixtures/rules/      rules.jsonl.zst, manifest.json - the committed
#                        eligibility parser run over fixtures/store
#   fixtures/eligibility/labels.jsonl.zst, manifest.json - the label rows for
#                        the fixture trials
#
# The selection is a pure function of the source files: source order is kept
# and every predicate is positional or id-based, so reruns are byte-identical
# (zstd level 10, sorted-key compact JSON). This mirrors scripts/make_fixture.sh,
# which rebuilds fixtures/judged from the BEIR zips the same way.
#
# Usage:
#   bash scripts/make_store_fixture.sh
#   SRC_DIR=... LABELS=... PYTHON=.venv/bin/python bash scripts/make_store_fixture.sh
set -euo pipefail
cd "$(dirname "$0")/.."

PYTHON=${PYTHON:-.venv/bin/python}
if ! "$PYTHON" -c "import zstandard" >/dev/null 2>&1; then
    PYTHON=python3
fi
if ! "$PYTHON" -c "import zstandard" >/dev/null 2>&1; then
    echo "error: a Python with the zstandard package is required (set PYTHON=...)" >&2
    exit 2
fi

SRC_DIR=${SRC_DIR:-data/parsed/v1}
LABELS=${LABELS:-data/labeling/v1/labels.jsonl.zst}
COUNT=${COUNT:-2000}
STORE_OUT=fixtures/store
RULES_OUT=fixtures/rules
LABELS_OUT=fixtures/eligibility

if [ ! -f "$SRC_DIR/docs.jsonl.zst" ]; then
    echo "error: no $SRC_DIR/docs.jsonl.zst; the parsed store is not committed" >&2
    exit 2
fi
if [ ! -f "$LABELS" ]; then
    echo "error: no $LABELS; the label store is not committed" >&2
    exit 2
fi

mkdir -p "$STORE_OUT" "$RULES_OUT" "$LABELS_OUT"

"$PYTHON" - "$SRC_DIR/docs.jsonl.zst" "$LABELS" "$STORE_OUT" "$LABELS_OUT" "$COUNT" <<'PY'
import hashlib
import io
import json
import sys
from pathlib import Path

import zstandard as zstd

source, labels_path, store_out, labels_out, count_text = sys.argv[1:6]
count = int(count_text)
store_dir = Path(store_out)
labels_dir = Path(labels_out)
level = 10


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def iter_zstd_jsonl(path):
    with open(path, "rb") as raw:
        reader = zstd.ZstdDecompressor().stream_reader(raw)
        with io.TextIOWrapper(reader, encoding="utf-8") as lines:
            for line in lines:
                if line.strip():
                    yield json.loads(line)


def write_zstd_lines(path, records):
    """Write compact JSON lines; returns (bytes, uncompressed_bytes, records)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    compressor = zstd.ZstdCompressor(
        level=level, write_checksum=False, write_content_size=True
    )
    uncompressed = 0
    written = 0
    with open(path, "wb") as raw:
        with compressor.stream_writer(raw, closefd=False) as stream:
            for record in records:
                payload = (canonical(record) + "\n").encode("utf-8")
                stream.write(payload)
                uncompressed += len(payload)
                written += 1
    return path.stat().st_size, uncompressed, written


labels = list(iter_zstd_jsonl(labels_path))
label_ncts = {row["trial_nct"] for row in labels}
selected = []
total = 0
for index, record in enumerate(iter_zstd_jsonl(source)):
    total += 1
    if index < count or record.get("nct_id") in label_ncts:
        selected.append(record)
if not selected:
    raise SystemExit(f"no records selected from {source}")

nct_ids = [record.get("nct_id", "") for record in selected]
if len(set(nct_ids)) != len(nct_ids):
    raise SystemExit("selected records contain duplicate nct_id values")
missing = label_ncts - set(nct_ids)
if missing:
    raise SystemExit(f"label trials missing from the fixture store: {sorted(missing)[:5]}")

docs_path = store_dir / "docs.jsonl.zst"
docs_bytes, docs_uncompressed, docs_records = write_zstd_lines(docs_path, selected)
nct_index = {nct: position for position, nct in enumerate(nct_ids)}
nct_path = store_dir / "nct_index.json.zst"
nct_bytes, nct_uncompressed, _ = write_zstd_lines(nct_path, [nct_index])
stats = {
    "counts": {
        "records": len(selected),
        "source_records": total,
        "nct_ids": len(nct_ids),
        "label_trials": len(label_ncts),
    },
    "selection": (
        f"source order; first {count} records plus every record referenced by "
        "the eligibility labels"
    ),
    "snapshot_date": selected[0].get("snapshot_date", ""),
}
stats_path = store_dir / "stats.json"
stats_path.write_text(canonical(stats) + "\n", encoding="utf-8", newline="\n")

manifest = {
    "format_version": 1,
    "selection": {
        "count": count,
        "label_trials": len(label_ncts),
        "rule": stats["selection"],
    },
    "source": {
        "file": str(Path(source)),
        "sha256": sha256(source),
        "records": total,
    },
    "files": [
        {
            "path": docs_path.name,
            "bytes": docs_bytes,
            "sha256": sha256(docs_path),
            "uncompressed_bytes": docs_uncompressed,
            "records": docs_records,
        },
        {
            "path": nct_path.name,
            "bytes": nct_bytes,
            "sha256": sha256(nct_path),
            "uncompressed_bytes": nct_uncompressed,
            "records": 1,
        },
    ],
    "zstd_level": level,
}
(store_dir / "manifest.json").write_text(
    json.dumps(manifest, indent=2, sort_keys=True) + "\n",
    encoding="utf-8",
    newline="\n",
)

label_rows = [row for row in labels if row["trial_nct"] in set(nct_ids)]
labels_out_path = labels_dir / "labels.jsonl.zst"
label_bytes, label_uncompressed, label_records = write_zstd_lines(
    labels_out_path, label_rows
)
labelers = {}
for row in label_rows:
    labelers[row.get("labeler", "")] = labelers.get(row.get("labeler", ""), 0) + 1
labels_manifest = {
    "source": {
        "file": str(Path(labels_path)),
        "sha256": sha256(labels_path),
        "rows": len(labels),
    },
    "files": [
        {
            "path": labels_out_path.name,
            "bytes": label_bytes,
            "sha256": sha256(labels_out_path),
            "uncompressed_bytes": label_uncompressed,
            "records": label_records,
        }
    ],
    "trials": len({row["trial_nct"] for row in label_rows}),
    "criteria": len({(row["trial_nct"], row["criterion_id"]) for row in label_rows}),
    "labelers": dict(sorted(labelers.items())),
}
(labels_dir / "manifest.json").write_text(
    json.dumps(labels_manifest, indent=2, sort_keys=True) + "\n",
    encoding="utf-8",
    newline="\n",
)
print(
    f"store: {docs_records} records ({total} source), {docs_bytes} bytes; "
    f"labels: {labels_manifest['trials']} trials, {label_records} rows"
)
PY

# Rules come from the committed parser, not from data/eligibility/v1 (that
# store predates parser v2). The CLI writes rules.jsonl.zst and manifest.json.
PYTHONPATH=python "$PYTHON" -m eligibility_parser.cli \
    --input "$STORE_OUT" --out "$RULES_OUT"

echo "wrote $STORE_OUT, $RULES_OUT, $LABELS_OUT"
