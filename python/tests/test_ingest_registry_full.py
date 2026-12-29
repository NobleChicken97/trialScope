"""Tests for the streaming full-registry ingest (scripts/ingest_registry_full.py).

Run from the repository root::

    .venv/bin/python -m pytest python/tests/test_ingest_registry_full.py -q
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "ingest_registry_full.py"
spec = importlib.util.spec_from_file_location("ingest_registry_full", SCRIPT)
assert spec is not None and spec.loader is not None
stream_ingest = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = stream_ingest
spec.loader.exec_module(stream_ingest)


def study(nct_id: str) -> dict:
    """A minimal API v2 study object the normalizer accepts."""
    return {"protocolSection": {"identificationModule": {"nctId": nct_id}}}


def allow_disk(monkeypatch) -> None:
    monkeypatch.setattr(stream_ingest, "free_bytes", lambda path: 100 * 1024**3)


def test_blocked_run_does_not_finalize_and_resumes(tmp_path, monkeypatch):
    out = tmp_path / "full"
    progress_path = tmp_path / "full.progress.json"
    allow_disk(monkeypatch)

    def first_page_then_block(token, page_size, max_attempts, timeout, backoff_base):
        if token is None:
            return [study("NCT00000001")], "tok-2", 2, 128, page_size
        raise stream_ingest.PageError(token, max_attempts, "HTTP 503")

    monkeypatch.setattr(stream_ingest, "fetch_page_degrading", first_page_then_block)
    rc = stream_ingest.main(["--out", str(out), "--snapshot", "2026-12-09", "--max-attempts", "1"])
    assert rc == 3

    assert (out / "docs.jsonl.zst").is_file()
    for name in ("manifest.json", "stats.json", "nct_index.json.zst"):
        assert not (out / name).exists(), f"{name} must not be written for a blocked run"
    progress = json.loads(progress_path.read_text(encoding="utf-8"))
    assert progress["finalized"] is False
    assert progress["blocked"]
    assert progress["page_token"] == "tok-2"
    assert progress["records"] == 1

    def resume_page(token, page_size, max_attempts, timeout, backoff_base):
        assert token == "tok-2"
        return [study("NCT00000002")], None, 2, 128, page_size

    monkeypatch.setattr(stream_ingest, "fetch_page_degrading", resume_page)
    rc = stream_ingest.main(["--out", str(out), "--snapshot", "2026-12-09", "--max-attempts", "1"])
    assert rc == 0
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["counts"]["records"] == 2
    progress = json.loads(progress_path.read_text(encoding="utf-8"))
    assert progress["finalized"] is True
    assert progress["blocked"] is None
    assert progress["records"] == 2


def test_clean_run_finalizes_store(tmp_path, monkeypatch):
    out = tmp_path / "full"
    progress_path = tmp_path / "full.progress.json"
    allow_disk(monkeypatch)
    pages = [
        ([study("NCT00000001")], "tok-2", 2, 128),
        ([study("NCT00000002")], None, 2, 128),
    ]

    def fetch(token, page_size, max_attempts, timeout, backoff_base):
        studies, next_token, total, body = pages.pop(0)
        return studies, next_token, total, body, page_size

    monkeypatch.setattr(stream_ingest, "fetch_page_degrading", fetch)
    rc = stream_ingest.main(["--out", str(out), "--snapshot", "2026-12-09", "--max-attempts", "1"])
    assert rc == 0
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["counts"]["records"] == 2
    assert (out / "stats.json").is_file()
    assert (out / "nct_index.json.zst").is_file()
    progress = json.loads(progress_path.read_text(encoding="utf-8"))
    assert progress["finalized"] is True
    assert progress["blocked"] is None
