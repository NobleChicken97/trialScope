"""Tests for the incremental registry refresh (scripts/refresh_registry.py).

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_refresh.py -q
"""

from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
import urllib.error
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "refresh_registry.py"
spec = importlib.util.spec_from_file_location("refresh_registry", SCRIPT)
assert spec is not None and spec.loader is not None
refresh = importlib.util.module_from_spec(spec)
# Dataclasses resolve their module through sys.modules while decorating.
sys.modules[spec.name] = refresh
spec.loader.exec_module(refresh)


def study(nct_id: str, title: str = "Title", updated: str = "2026-12-07") -> dict:
    """A minimal API v2 study object."""
    return {
        "protocolSection": {
            "identificationModule": {"nctId": nct_id, "briefTitle": title},
            "statusModule": {"lastUpdatePostDateStruct": {"date": updated}},
        }
    }


def title_of(study_obj: dict) -> str:
    return study_obj["protocolSection"]["identificationModule"]["briefTitle"]


def write_raw(tmp_path: Path, studies: list[dict]) -> tuple[Path, Path]:
    raw = tmp_path / "sample.jsonl"
    raw.write_text("".join(json.dumps(s) + "\n" for s in studies), encoding="utf-8")
    manifest = raw.with_suffix(".manifest.json")
    manifest.write_text(json.dumps({"studies": len(studies)}), encoding="utf-8")
    return raw, manifest


# ---------------------------------------------------------------------------
# Merge
# ---------------------------------------------------------------------------


def test_merge_dedupes_by_nct_id():
    existing = [study("NCT00000001"), study("NCT00000002")]
    fetched = [study("NCT00000002", title="Updated"), study("NCT00000002", title="Updated")]
    merged, report = refresh.merge_studies(existing, fetched)
    assert [refresh.study_nct(s) for s in merged] == ["NCT00000001", "NCT00000002"]
    assert title_of(merged[1]) == "Updated"
    assert report.fetched == 2
    assert report.updated == 1
    assert report.unchanged == 1
    assert report.appended == 0


def test_updated_study_replaces_existing():
    existing = [study("NCT00000001", title="old"), study("NCT00000002")]
    fetched = [study("NCT00000001", title="new")]
    merged, report = refresh.merge_studies(existing, fetched)
    assert len(merged) == 2
    assert title_of(merged[0]) == "new"
    assert report.updated == 1
    assert report.appended == 0
    assert report.merged == 1


def test_new_study_appends():
    existing = [study("NCT00000001")]
    fetched = [study("NCT00000009")]
    merged, report = refresh.merge_studies(existing, fetched)
    assert [refresh.study_nct(s) for s in merged] == ["NCT00000001", "NCT00000009"]
    assert report.appended == 1
    assert report.updated == 0


def test_fetch_without_nct_is_skipped():
    merged, report = refresh.merge_studies([study("NCT00000001")], [{"protocolSection": {}}])
    assert len(merged) == 1
    assert report.skipped == 1
    assert report.merged == 0


# ---------------------------------------------------------------------------
# API filter and paging
# ---------------------------------------------------------------------------


class FakeResponse:
    def __init__(self, payload: dict) -> None:
        self._body = json.dumps(payload).encode("utf-8")

    def __enter__(self) -> FakeResponse:
        return self

    def __exit__(self, *exc_info: object) -> bool:
        return False

    def read(self) -> bytes:
        return self._body


def test_update_filter_uses_the_verified_advanced_area():
    assert refresh.update_filter("2026-12-01") == "AREA[LastUpdatePostDate]RANGE[2026-12-01,MAX]"


def test_fetch_updates_pages_with_the_verified_filter():
    urls: list[str] = []
    pages = [
        {"totalCount": 2, "studies": [study("NCT00000001")], "nextPageToken": "next"},
        {"studies": [study("NCT00000002")]},
    ]

    def opener(url: str, timeout: int = 60) -> FakeResponse:
        urls.append(url)
        return FakeResponse(pages.pop(0))

    fetched = refresh.fetch_updates("2026-12-01", opener=opener, sleep=lambda _: None)
    assert [refresh.study_nct(s) for s in fetched] == ["NCT00000001", "NCT00000002"]
    assert len(urls) == 2
    for url in urls:
        params = parse_qs(urlsplit(url).query)
        assert params["filter.advanced"] == ["AREA[LastUpdatePostDate]RANGE[2026-12-01,MAX]"]
    assert parse_qs(urlsplit(urls[1]).query)["pageToken"] == ["next"]


# ---------------------------------------------------------------------------
# Manifest
# ---------------------------------------------------------------------------


def test_manifest_timestamp_update(tmp_path):
    manifest = tmp_path / "sample.manifest.json"
    manifest.write_text(json.dumps({"studies": 2, "source": "x"}), encoding="utf-8")
    updated = refresh.update_manifest(
        manifest,
        snapshot="2026-12-08",
        studies=3,
        fetched=1,
        last_update_post_date="2026-12-07",
    )
    assert updated["snapshot_date"] == "2026-12-08"
    assert updated["last_update_post_date"] == "2026-12-07"
    assert updated["studies"] == 3
    assert updated["last_fetched"] == 1
    assert updated["source"] == "x"
    assert "last_refresh" in updated
    on_disk = json.loads(manifest.read_text(encoding="utf-8"))
    assert on_disk["snapshot_date"] == "2026-12-08"


def test_resolve_store_reads_markers_from_parsed_manifest(tmp_path):
    parsed = tmp_path / "parsed"
    parsed.mkdir()
    (parsed / "docs.jsonl.zst").write_bytes(b"")
    raw = tmp_path / "raw.jsonl"
    raw.write_text("", encoding="utf-8")
    (parsed / "manifest.json").write_text(
        json.dumps({"snapshot_date": "2026-12-06", "input": {"file": str(raw)}}),
        encoding="utf-8",
    )
    layout = refresh.resolve_store(parsed)
    assert layout.raw_path == raw
    assert layout.default_since() == "2026-12-06"


# ---------------------------------------------------------------------------
# main()
# ---------------------------------------------------------------------------


def test_dry_run_changes_nothing(tmp_path, monkeypatch):
    raw, manifest = write_raw(tmp_path, [study("NCT00000001")])
    before_raw = raw.read_bytes()
    before_manifest = manifest.read_bytes()
    monkeypatch.setattr(
        refresh,
        "fetch_updates",
        lambda *args, **kwargs: [study("NCT00000001", title="new"), study("NCT00000002")],
    )
    monkeypatch.setattr(
        refresh, "run_rebuild", lambda *args, **kwargs: pytest.fail("dry run must not rebuild")
    )
    assert (
        refresh.main(
            [
                "--store",
                str(raw),
                "--since",
                "2026-12-06",
                "--snapshot",
                "2026-12-08",
                "--dry-run",
            ]
        )
        == 0
    )
    assert raw.read_bytes() == before_raw
    assert manifest.read_bytes() == before_manifest


def test_api_failure_keeps_store_intact(tmp_path, monkeypatch):
    raw, manifest = write_raw(tmp_path, [study("NCT00000001")])
    before_raw = raw.read_bytes()
    before_manifest = manifest.read_bytes()

    def boom(*args, **kwargs):
        raise urllib.error.URLError("connection refused")

    monkeypatch.setattr(refresh, "fetch_updates", boom)
    with pytest.raises(urllib.error.URLError):
        refresh.main(["--store", str(raw), "--since", "2026-12-06", "--snapshot", "2026-12-08"])
    assert raw.read_bytes() == before_raw
    assert manifest.read_bytes() == before_manifest


def test_failed_rebuild_keeps_markers_and_next_run_retries(tmp_path, monkeypatch):
    raw, manifest = write_raw(tmp_path, [study("NCT00000001")])
    manifest.write_text(
        json.dumps({"studies": 1, "snapshot_date": "2026-12-06"}),
        encoding="utf-8",
    )
    before_manifest = manifest.read_bytes()

    def failing_rebuild(*args, **kwargs):
        raise subprocess.CalledProcessError(1, ["build_index"])

    monkeypatch.setattr(refresh, "run_rebuild", failing_rebuild)
    monkeypatch.setattr(refresh, "fetch_updates", lambda *args, **kwargs: [study("NCT00000002")])
    with pytest.raises(subprocess.CalledProcessError):
        refresh.main(["--store", str(raw), "--snapshot", "2026-12-08"])

    # The raw store was written before the rebuild, but the markers did not move.
    assert manifest.read_bytes() == before_manifest
    assert [refresh.study_nct(s) for s in refresh.read_jsonl(raw)] == [
        "NCT00000001",
        "NCT00000002",
    ]

    # The next default run fetches from the old marker and rebuilds again.
    seen_since: list[str] = []

    def fetch_again(since, **kwargs):
        seen_since.append(since)
        return [study("NCT00000002")]

    pointer = tmp_path / "CURRENT"

    def ok_rebuild(raw_path, snapshot, **kwargs):
        refresh.write_pointer(kwargs["pointer"], "v2")
        return {"parsed": "v1", "eligibility": "v1", "index": "v2"}

    monkeypatch.setattr(refresh, "fetch_updates", fetch_again)
    monkeypatch.setattr(refresh, "run_rebuild", ok_rebuild)
    assert (
        refresh.main(["--store", str(raw), "--snapshot", "2026-12-08", "--pointer", str(pointer)])
        == 0
    )
    assert seen_since == ["2026-12-06"]
    updated = json.loads(manifest.read_text(encoding="utf-8"))
    assert updated["snapshot_date"] == "2026-12-08"
    assert updated["last_update_post_date"] == "2026-12-07"
    assert updated["studies"] == 2
    assert updated["last_fetched"] == 1
    assert pointer.read_text(encoding="utf-8").strip() == "v2"


def test_successful_rebuild_updates_markers(tmp_path, monkeypatch):
    raw, manifest = write_raw(tmp_path, [study("NCT00000001")])
    manifest.write_text(
        json.dumps({"studies": 1, "snapshot_date": "2026-12-06"}),
        encoding="utf-8",
    )
    pointer = tmp_path / "CURRENT"
    monkeypatch.setattr(refresh, "fetch_updates", lambda *args, **kwargs: [study("NCT00000002")])

    def ok_rebuild(raw_path, snapshot, **kwargs):
        refresh.write_pointer(kwargs["pointer"], "v2")
        return {"parsed": "v1", "eligibility": "v1", "index": "v2"}

    monkeypatch.setattr(refresh, "run_rebuild", ok_rebuild)
    assert (
        refresh.main(["--store", str(raw), "--snapshot", "2026-12-08", "--pointer", str(pointer)])
        == 0
    )
    updated = json.loads(manifest.read_text(encoding="utf-8"))
    assert updated["snapshot_date"] == "2026-12-08"
    assert updated["last_update_post_date"] == "2026-12-07"
    assert updated["studies"] == 2
    assert updated["last_fetched"] == 1


def test_no_updated_studies_does_not_advance_markers(tmp_path, monkeypatch):
    raw, manifest = write_raw(tmp_path, [study("NCT00000001")])
    manifest.write_text(
        json.dumps({"studies": 1, "snapshot_date": "2026-12-06"}),
        encoding="utf-8",
    )
    before_manifest = manifest.read_bytes()
    monkeypatch.setattr(refresh, "fetch_updates", lambda *args, **kwargs: [])
    monkeypatch.setattr(
        refresh, "run_rebuild", lambda *args, **kwargs: pytest.fail("must not rebuild")
    )
    assert refresh.main(["--store", str(raw), "--snapshot", "2026-12-08"]) == 0
    assert manifest.read_bytes() == before_manifest
