"""Command line: parse a normalized store into eligibility rule sets.

Reads ``docs.jsonl.zst`` from the input directory (default
``data/parsed/v1``), parses the ``eligibility_text`` of each record, and
writes ``rules.jsonl.zst`` plus ``manifest.json`` to the output directory
(default ``data/eligibility/v1``).

Usage::

    PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli \\
        --input data/parsed/v1 --out data/eligibility/v1 --limit 100

The rules file holds one compact JSON rule set per line, in record order,
with fields in the Rust struct order (``trial_nct``, ``criteria``). Records
without eligibility text are counted in the manifest and skipped. The
manifest is canonical JSON (sorted keys) and records the input checksum, the
counts by kind and polarity, the confidence histogram and the unstructured
rate.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import sys
from collections import Counter
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import zstandard as zstd

from eligibility_parser.parser import (
    PARSER_VERSION,
    UNSTRUCTURED_DEFINITION,
    is_unstructured,
    parse_trial,
    to_json_line,
)

#: On-disk rules layout version; bump when the file set or formats change.
FORMAT_VERSION = 1

DOCS_FILE = "docs.jsonl.zst"
RULES_FILE = "rules.jsonl.zst"
MANIFEST_FILE = "manifest.json"

#: zstd level for the rules file; fixed so a rerun is byte-identical.
ZSTD_LEVEL = 10


def _sha256_file(path: Path, chunk_size: int = 1 << 20) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(chunk_size), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _iter_records(path: Path, limit: int | None) -> Iterator[dict[str, Any]]:
    """Stream records from a zstd-compressed JSONL file."""
    with open(path, "rb") as raw:
        reader = zstd.ZstdDecompressor().stream_reader(raw)
        with io.TextIOWrapper(reader, encoding="utf-8") as lines:
            for index, line in enumerate(lines):
                if limit is not None and index >= limit:
                    return
                if line.strip():
                    yield json.loads(line)


def _canonical_json(value: object) -> str:
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def parse_store(
    input_dir: str | Path,
    out_dir: str | Path,
    limit: int | None = None,
    zstd_level: int = ZSTD_LEVEL,
) -> dict[str, Any]:
    """Parse the store at ``input_dir`` and write rules plus manifest."""
    source = Path(input_dir)
    docs_path = source / DOCS_FILE if source.is_dir() else source
    if not docs_path.is_file():
        raise FileNotFoundError(f"no {DOCS_FILE} under {source}")
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)

    records = 0
    records_with_text = 0
    records_without_text = 0
    trials_with_criteria = 0
    total_criteria = 0
    kind_counts: Counter[str] = Counter()
    polarity_counts: Counter[str] = Counter()
    confidence_counts: Counter[float] = Counter()
    unstructured = 0

    rules_path = out / RULES_FILE
    rules_tmp = rules_path.with_name(rules_path.name + ".tmp")
    uncompressed_bytes = 0
    compressor = zstd.ZstdCompressor(
        level=zstd_level, write_checksum=False, write_content_size=True
    )
    with open(rules_tmp, "wb") as raw:
        with compressor.stream_writer(raw, closefd=False) as stream:
            for record in _iter_records(docs_path, limit):
                records += 1
                rule_set = parse_trial(record)
                if not rule_set["trial_nct"]:
                    continue
                if not rule_set["criteria"]:
                    records_without_text += 1
                    continue
                records_with_text += 1
                trials_with_criteria += 1
                for criterion in rule_set["criteria"]:
                    total_criteria += 1
                    kind_counts[criterion["kind"]] += 1
                    polarity_counts[criterion["polarity"]] += 1
                    confidence_counts[criterion["confidence"]] += 1
                    unstructured += int(is_unstructured(criterion["kind"], criterion["slots"]))
                payload = (to_json_line(rule_set) + "\n").encode("utf-8")
                stream.write(payload)
                uncompressed_bytes += len(payload)
    os.replace(rules_tmp, rules_path)

    manifest: dict[str, Any] = {
        "format_version": FORMAT_VERSION,
        "parser_version": PARSER_VERSION,
        "input": {
            "file": str(docs_path),
            "bytes": docs_path.stat().st_size,
            "sha256": _sha256_file(docs_path),
            "limit": limit,
        },
        "counts": {
            "records": records,
            "records_with_text": records_with_text,
            "records_without_text": records_without_text,
            "trials_with_criteria": trials_with_criteria,
            "criteria": total_criteria,
        },
        "kind_distribution": dict(kind_counts.most_common()),
        "polarity_distribution": dict(polarity_counts.most_common()),
        "confidence_histogram": {
            _confidence_key(confidence): confidence_counts[confidence]
            for confidence in sorted(confidence_counts, reverse=True)
        },
        "unstructured": {
            "definition": UNSTRUCTURED_DEFINITION,
            "criteria": unstructured,
            "rate": round(unstructured / total_criteria, 4) if total_criteria else 0.0,
        },
        "files": [
            {
                "path": RULES_FILE,
                "bytes": rules_path.stat().st_size,
                "sha256": _sha256_file(rules_path),
                "uncompressed_bytes": uncompressed_bytes,
                "records": trials_with_criteria,
            }
        ],
    }
    manifest_path = out / MANIFEST_FILE
    manifest_tmp = manifest_path.with_name(manifest_path.name + ".tmp")
    manifest_tmp.write_text(_canonical_json(manifest) + "\n", encoding="utf-8", newline="\n")
    os.replace(manifest_tmp, manifest_path)
    return manifest


def _confidence_key(confidence: float) -> str:
    """Exact confidence value as a histogram key.

    ``repr`` is the shortest round-tripping form, so every distinct bucket
    value keeps its own key (rounding to one or two decimals merges values
    that differ only below the cut) and ``float(key)`` recovers the value.
    """
    return repr(confidence)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="eligibility-parser",
        description="Parse eligibility criteria from a normalized trial store.",
    )
    parser.add_argument(
        "--input", default="data/parsed/v1", help="normalized store directory or docs.jsonl.zst"
    )
    parser.add_argument(
        "--out", default="data/eligibility/v1", help="output directory for rules and manifest"
    )
    parser.add_argument(
        "--limit", type=int, default=None, help="process at most N records from the store"
    )
    args = parser.parse_args(argv)
    try:
        manifest = parse_store(args.input, args.out, limit=args.limit)
    except FileNotFoundError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    counts = manifest["counts"]
    print(
        f"records: {counts['records']} "
        f"(with text: {counts['records_with_text']}, "
        f"without: {counts['records_without_text']})"
    )
    print(f"criteria: {counts['criteria']}")
    print(f"unstructured rate: {manifest['unstructured']['rate']}")
    print(f"wrote {Path(args.out) / RULES_FILE} and {Path(args.out) / MANIFEST_FILE}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
