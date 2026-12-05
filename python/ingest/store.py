"""Deterministic compressed document store, NCT lookup, manifest and stats.

Layout of an output directory (format version 1):

- ``docs.jsonl.zst``     normalized records, one canonical JSON object per line,
                         zstd-compressed; line order defines the doc ID.
- ``nct_index.json.zst`` NCT ID -> doc ID object, keys sorted, zstd-compressed.
- ``stats.json``         status/phase/condition distributions and missing rates.
- ``manifest.json``      snapshot date, counts, parser version and per-file sha256.

Every output is a pure function of the input records and the arguments: no
timestamps are written anywhere, JSON is canonical (sorted keys, no ASCII
escaping) and lines use LF, so a rerun on the same snapshot is byte-identical.
"""

from __future__ import annotations

import hashlib
import json
import os
from collections import Counter
from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path

import zstandard as zstd

from ingest.parse import ParseStats
from ingest.schema import PARSER_VERSION, SCHEMA_VERSION, TrialRecord

#: On-disk store layout version; bump when the file set or formats change.
FORMAT_VERSION = 1

#: Default zstd level: a size/speed compromise that is still fast on the full
#: corpus. The level is recorded in the manifest so a store is reproducible.
ZSTD_LEVEL_DEFAULT = 10

DOCS_FILE = "docs.jsonl.zst"
NCT_INDEX_FILE = "nct_index.json.zst"
STATS_FILE = "stats.json"
MANIFEST_FILE = "manifest.json"

#: Record fields whose missing rate is reported (everything content-bearing).
TRACKED_MISSING_FIELDS = (
    "brief_title",
    "official_title",
    "summary",
    "description",
    "conditions",
    "keywords",
    "interventions",
    "arms",
    "outcomes",
    "min_age",
    "max_age",
    "sex",
    "healthy_volunteers",
    "eligibility_text",
    "phase",
    "status",
    "study_type",
    "countries",
    "start_date",
    "completion_date",
    "last_update_date",
    "enrollment",
    "mesh_conditions",
    "mesh_interventions",
)

#: Text fields whose maximum length is reported (they are the long ones).
TEXT_FIELDS = ("summary", "description", "eligibility_text")


def canonical_json(obj: object) -> str:
    """Canonical JSON: sorted keys, no whitespace, unicode kept as characters."""
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def sha256_file(path: str | Path, chunk_size: int = 1 << 20) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(chunk_size), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _is_missing(value: object) -> bool:
    if value is None:
        return True
    if isinstance(value, (str, list, dict)) and len(value) == 0:
        return True
    return False


class _StatsAccumulator:
    """Streaming stats collector: constant memory apart from the counters."""

    def __init__(self) -> None:
        self.records = 0
        self.status: Counter[str] = Counter()
        self.phase: Counter[str] = Counter()
        self.conditions: Counter[str] = Counter()
        self.condition_display: dict[str, str] = {}
        self.missing: Counter[str] = Counter()
        self.max_text_length: dict[str, int] = dict.fromkeys(TEXT_FIELDS, 0)

    def add(self, record: TrialRecord) -> None:
        self.records += 1
        self.status[record["status"] or "MISSING"] += 1
        self.phase[record["phase"] or "MISSING"] += 1
        for condition in record["conditions"]:
            key = condition.casefold()
            self.conditions[key] += 1
            self.condition_display.setdefault(key, condition)
        for name in TRACKED_MISSING_FIELDS:
            if _is_missing(record.get(name)):  # type: ignore[literal-required]
                self.missing[name] += 1
        for name in TEXT_FIELDS:
            value = record[name]  # type: ignore[literal-required]
            if isinstance(value, str):
                self.max_text_length[name] = max(self.max_text_length[name], len(value))

    def to_dict(self, parse_stats: ParseStats) -> dict[str, object]:
        total = self.records or 1
        top_conditions = sorted(
            self.conditions.items(), key=lambda item: (-item[1], item[0])
        )[:20]
        return {
            "records": self.records,
            "status_distribution": dict(
                sorted(self.status.items(), key=lambda item: (-item[1], item[0]))
            ),
            "phase_distribution": dict(
                sorted(self.phase.items(), key=lambda item: (-item[1], item[0]))
            ),
            "top_conditions": [
                {"condition": self.condition_display[key], "count": count}
                for key, count in top_conditions
            ],
            "missing_field_rates": {
                name: {
                    "missing": self.missing[name],
                    "rate": round(self.missing[name] / total, 4),
                }
                for name in TRACKED_MISSING_FIELDS
            },
            "max_text_lengths": dict(self.max_text_length),
            "parse": parse_stats.to_dict(),
        }


@dataclass
class StoreResult:
    """What write_store produced, for the CLI summary and tests."""

    out_dir: Path
    manifest: dict[str, object]
    stats: dict[str, object]
    records: int
    docs_uncompressed_bytes: int


def _write_zstd_bytes(path: Path, payload: bytes, level: int) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_bytes(zstd.ZstdCompressor(level=level).compress(payload))
    os.replace(tmp, path)


def write_store(
    records: Iterable[TrialRecord],
    out_dir: str | Path,
    snapshot_date: str,
    parse_stats: ParseStats,
    input_info: dict[str, object],
    zstd_level: int = ZSTD_LEVEL_DEFAULT,
) -> StoreResult:
    """Consume ``records`` once and write the full store described above.

    ``input_info`` must carry ``file``, ``bytes`` and ``sha256`` of the input;
    ``lines`` is filled from ``parse_stats`` after the stream is consumed.
    """
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)

    docs_path = out / DOCS_FILE
    docs_tmp = docs_path.with_name(docs_path.name + ".tmp")
    nct_index: dict[str, int] = {}
    accumulator = _StatsAccumulator()
    doc_id = 0
    uncompressed_bytes = 0

    compressor = zstd.ZstdCompressor(
        level=zstd_level, write_checksum=False, write_content_size=True
    )
    with open(docs_tmp, "wb") as raw:
        with compressor.stream_writer(raw, closefd=False) as stream:
            for record in records:
                line = canonical_json(record) + "\n"
                payload = line.encode("utf-8")
                stream.write(payload)
                uncompressed_bytes += len(payload)
                nct_index[record["nct_id"]] = doc_id
                doc_id += 1
                accumulator.add(record)
    os.replace(docs_tmp, docs_path)

    level = zstd_level
    nct_payload = canonical_json(dict(sorted(nct_index.items()))).encode("utf-8")
    _write_zstd_bytes(out / NCT_INDEX_FILE, nct_payload, level)

    stats = accumulator.to_dict(parse_stats)
    stats_path = out / STATS_FILE
    stats_tmp = stats_path.with_name(stats_path.name + ".tmp")
    stats_tmp.write_text(canonical_json(stats) + "\n", encoding="utf-8", newline="\n")
    os.replace(stats_tmp, stats_path)

    files = [
        {
            "path": DOCS_FILE,
            "bytes": docs_path.stat().st_size,
            "sha256": sha256_file(docs_path),
            "uncompressed_bytes": uncompressed_bytes,
            "records": accumulator.records,
        },
        {
            "path": NCT_INDEX_FILE,
            "bytes": (out / NCT_INDEX_FILE).stat().st_size,
            "sha256": sha256_file(out / NCT_INDEX_FILE),
            "uncompressed_bytes": len(nct_payload),
            "records": len(nct_index),
        },
        {
            "path": STATS_FILE,
            "bytes": stats_path.stat().st_size,
            "sha256": sha256_file(stats_path),
        },
    ]

    manifest: dict[str, object] = {
        "format_version": FORMAT_VERSION,
        "schema_version": SCHEMA_VERSION,
        "parser_version": PARSER_VERSION,
        "snapshot_date": snapshot_date,
        "zstd_level": level,
        "input": {
            "file": input_info.get("file"),
            "bytes": input_info.get("bytes"),
            "sha256": input_info.get("sha256"),
            "lines": parse_stats.input_lines,
        },
        "counts": {
            "records": accumulator.records,
            "nct_ids": len(nct_index),
            "duplicate_nct_id": parse_stats.duplicate_nct_id,
            "malformed_json": parse_stats.malformed_json,
            "malformed_utf8": parse_stats.malformed_utf8,
            "missing_nct_id": parse_stats.missing_nct_id,
            "non_object_records": parse_stats.non_object_records,
        },
        "files": files,
    }
    manifest_path = out / MANIFEST_FILE
    manifest_tmp = manifest_path.with_name(manifest_path.name + ".tmp")
    manifest_tmp.write_text(
        canonical_json(manifest) + "\n", encoding="utf-8", newline="\n"
    )
    os.replace(manifest_tmp, manifest_path)

    return StoreResult(
        out_dir=out,
        manifest=manifest,
        stats=stats,
        records=accumulator.records,
        docs_uncompressed_bytes=uncompressed_bytes,
    )
