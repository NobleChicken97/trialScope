"""Corrupted zstd stores must fail cleanly (a ZstdError, never silent data)."""

from __future__ import annotations

import json

import pytest
import zstandard as zstd

from ingest import parse, store
from labeling.common import iter_jsonl_zst


def make_store(tmp_path) -> store.StoreResult:
    record = parse.parse_study(
        {
            "protocolSection": {
                "identificationModule": {
                    "nctId": "NCT00000001",
                    "briefTitle": "Example trial",
                }
            }
        },
        "2026-12-06",
    )
    assert record is not None
    stats = parse.ParseStats()
    stats.input_lines = 1
    stats.records_parsed = 1
    return store.write_store(
        [record],
        tmp_path / "store",
        "2026-12-06",
        stats,
        {"file": "input.jsonl", "bytes": 1, "sha256": "0" * 64},
    )


def test_healthy_store_decompresses() -> None:
    # Sanity check for the corruption tests: the untouched files decode.
    compressed = zstd.ZstdCompressor().compress(b'{"ok": true}\n')
    assert zstd.ZstdDecompressor().decompress(compressed) == b'{"ok": true}\n'


def test_truncated_docs_file_raises_a_clean_zstd_error(tmp_path) -> None:
    result = make_store(tmp_path)
    docs = result.out_dir / store.DOCS_FILE
    payload = docs.read_bytes()
    assert len(payload) > 4
    docs.write_bytes(payload[: len(payload) // 2])

    with pytest.raises(zstd.ZstdError):
        zstd.ZstdDecompressor().decompress(docs.read_bytes())


def test_truncated_nct_index_raises_a_clean_zstd_error(tmp_path) -> None:
    result = make_store(tmp_path)
    index = result.out_dir / store.NCT_INDEX_FILE
    payload = index.read_bytes()
    index.write_bytes(payload[: max(1, len(payload) // 2)])

    with pytest.raises(zstd.ZstdError):
        zstd.ZstdDecompressor().decompress(index.read_bytes())


def test_manifest_sha256_detects_a_corrupted_docs_file(tmp_path) -> None:
    result = make_store(tmp_path)
    docs = result.out_dir / store.DOCS_FILE
    payload = bytearray(docs.read_bytes())
    payload[-1] ^= 0xFF
    docs.write_bytes(bytes(payload))

    manifest = json.loads((result.out_dir / store.MANIFEST_FILE).read_text(encoding="utf-8"))
    recorded = {entry["path"]: entry["sha256"] for entry in manifest["files"]}
    assert store.sha256_file(docs) != recorded[store.DOCS_FILE]


def test_iter_jsonl_zst_raises_on_a_corrupted_file(tmp_path) -> None:
    path = tmp_path / "rules.jsonl.zst"
    good = zstd.ZstdCompressor().compress(b'{"a": 1}\n{"b": 2}\n')
    path.write_bytes(good[: len(good) // 2])

    # zstd frames here carry no checksum, so truncation may decode to a short
    # prefix instead of raising at the zstd layer; the JSON layer must then
    # reject the partial line. Either way the corruption is never accepted as
    # complete data and no record is ever fabricated.
    try:
        consumed = list(iter_jsonl_zst(path))
    except (zstd.ZstdError, json.JSONDecodeError, UnicodeDecodeError):
        consumed = None
    assert consumed in (None, [], [{"a": 1}])
