"""Ingestion CLI.

Usage (from the repository root)::

    PYTHONPATH=python .venv/bin/python -m ingest.cli \\
        --input data/raw/sample-10000.jsonl \\
        --out data/parsed/v1 \\
        --snapshot 2026-12-06

Streams the input once, writes ``docs.jsonl.zst``, ``nct_index.json.zst``,
``stats.json`` and ``manifest.json`` into ``--out``, and prints a summary with
counts, output sizes and throughput. Exits 0 on success (malformed input lines
are reported, not fatal), 2 on bad arguments, 1 if no record could be parsed.
"""

from __future__ import annotations

import argparse
import re
import sys
import time
from pathlib import Path

from ingest import parse, store
from ingest.schema import MAX_FIELD_CHARS

_SNAPSHOT_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="python -m ingest.cli",
        description="Normalize ClinicalTrials.gov API v2 JSONL into a compressed store.",
    )
    parser.add_argument("--input", required=True, help="input JSONL file")
    parser.add_argument("--out", required=True, help="output directory for the store")
    parser.add_argument(
        "--snapshot",
        required=True,
        help="registry snapshot date recorded in the manifest (YYYY-MM-DD)",
    )
    parser.add_argument(
        "--zstd-level",
        type=int,
        default=store.ZSTD_LEVEL_DEFAULT,
        help=f"zstd compression level 1-22 (default {store.ZSTD_LEVEL_DEFAULT})",
    )
    parser.add_argument(
        "--max-field-chars",
        type=int,
        default=MAX_FIELD_CHARS,
        help=f"documented cap for any single text field (default {MAX_FIELD_CHARS})",
    )
    return parser


def _human_bytes(size: int) -> str:
    value = float(size)
    for unit in ("B", "KiB", "MiB", "GiB"):
        if value < 1024 or unit == "GiB":
            return f"{value:.1f} {unit}" if unit != "B" else f"{int(value)} B"
        value /= 1024
    raise AssertionError("unreachable")


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)

    if not _SNAPSHOT_RE.match(args.snapshot):
        print(f"error: --snapshot must be YYYY-MM-DD, got {args.snapshot!r}", file=sys.stderr)
        return 2
    input_path = Path(args.input)
    if not input_path.is_file():
        print(f"error: input file not found: {input_path}", file=sys.stderr)
        return 2
    if not 1 <= args.zstd_level <= 22:
        print("error: --zstd-level must be between 1 and 22", file=sys.stderr)
        return 2
    if args.max_field_chars <= 0:
        print("error: --max-field-chars must be positive", file=sys.stderr)
        return 2

    started = time.perf_counter()
    input_info = {
        "file": input_path.name,
        "bytes": input_path.stat().st_size,
        "sha256": store.sha256_file(input_path),
    }
    stats = parse.ParseStats()
    records = parse.parse_file(
        str(input_path), args.snapshot, stats, args.max_field_chars
    )
    result = store.write_store(
        records,
        args.out,
        args.snapshot,
        stats,
        input_info,
        args.zstd_level,
    )
    elapsed = time.perf_counter() - started
    throughput = result.records / elapsed if elapsed > 0 else 0.0

    print(f"ingested {result.records} records -> {result.out_dir}")
    print(
        f"  input:   {input_path} ({stats.input_lines} lines, "
        f"{input_info['bytes']} bytes)"
    )
    print(
        "  dropped: "
        f"duplicate_nct_id={stats.duplicate_nct_id} "
        f"malformed_json={stats.malformed_json} "
        f"malformed_utf8={stats.malformed_utf8} "
        f"missing_nct_id={stats.missing_nct_id} "
        f"non_object={stats.non_object_records}"
    )
    for entry in result.manifest["files"]:  # type: ignore[index]
        print(f"  store:   {entry['path']} {_human_bytes(entry['bytes'])}")
    print(f"  time:    {elapsed:.2f} s ({throughput:.0f} studies/s)")

    if result.records == 0:
        print("error: no records parsed from input", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
