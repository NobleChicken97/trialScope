#!/usr/bin/env python3
"""Incremental refresh of the browsPriv registry sample store.

Fetches only the ClinicalTrials.gov studies updated since the last snapshot
marker, merges them into the raw JSONL store keyed by NCT id (updated studies
replace, new studies append), and - unless ``--dry-run`` - rebuilds the parsed
store, the eligibility rules and the index into new version directories and
flips the ``data/indexes/CURRENT`` pointer, leaving the previous version
intact.

The update filter was verified against the live v2 API::

    filter.advanced=AREA[LastUpdatePostDate]RANGE[2026-12-01,MAX]

The simpler ``filter.lastUpdatePostDate=`` parameter is rejected by the API as
an unknown parameter.

Usage (from the repository root)::

    .venv/bin/python scripts/refresh_registry.py \
        --store data/parsed/v1 --since 2026-12-06 --snapshot 2026-12-08 --dry-run

Exit codes: 0 on success, 2 on bad arguments or a missing store, 1 when the
fetch or the rebuild fails. A failed fetch happens before anything is written,
so the store stays intact; a failed rebuild leaves the raw store updated but
the pointer untouched and the snapshot markers unchanged, so the next run
fetches the same updates again and retries the rebuild instead of skipping it.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BASE_URL = "https://clinicaltrials.gov/api/v2/studies"
DEFAULT_STORE = "data/parsed/v1"
DEFAULT_POINTER = "data/indexes/CURRENT"
DEFAULT_RAW_DIR = Path("data/raw")
DEFAULT_PARSED_ROOT = Path("data/parsed")
DEFAULT_ELIGIBILITY_ROOT = Path("data/eligibility")
DEFAULT_INDEX_ROOT = Path("data/indexes")
VERSION_RE = re.compile(r"v(\d+)")
PAGE_SIZE = 1000
RETRIES = 5


# ---------------------------------------------------------------------------
# Study helpers
# ---------------------------------------------------------------------------


def study_nct(study: dict) -> str | None:
    """NCT id of an API v2 study, tolerating flattened fixtures."""
    protocol = study.get("protocolSection")
    if isinstance(protocol, dict):
        identification = protocol.get("identificationModule")
        if isinstance(identification, dict):
            nct = identification.get("nctId")
            if isinstance(nct, str) and nct:
                return nct
    nct = study.get("nctId")
    return nct if isinstance(nct, str) and nct else None


def study_last_update(study: dict) -> str | None:
    """lastUpdatePostDate of an API v2 study (YYYY-MM-DD or YYYY-MM)."""
    protocol = study.get("protocolSection")
    if isinstance(protocol, dict):
        status = protocol.get("statusModule")
        if isinstance(status, dict):
            struct = status.get("lastUpdatePostDateStruct")
            if isinstance(struct, dict):
                value = struct.get("date")
                if isinstance(value, str) and value:
                    return value
    value = study.get("lastUpdatePostDate")
    return value if isinstance(value, str) and value else None


# ---------------------------------------------------------------------------
# Merge
# ---------------------------------------------------------------------------


@dataclass
class MergeReport:
    """Counts for one merge of fetched studies into the raw store."""

    fetched: int = 0
    updated: int = 0
    appended: int = 0
    unchanged: int = 0
    skipped: int = 0

    @property
    def merged(self) -> int:
        """Fetched studies that changed the store (updated plus new)."""
        return self.updated + self.appended

    def summary(self) -> str:
        return (
            f"fetched={self.fetched} merged={self.merged} "
            f"(updated={self.updated} new={self.appended}) "
            f"unchanged={self.unchanged} skipped={self.skipped}"
        )


def merge_studies(
    existing: list[dict], fetched: list[dict]
) -> tuple[list[dict], MergeReport]:
    """Merge ``fetched`` into ``existing`` by NCT id, preserving store order.

    Updated studies replace the existing record in place; new studies append
    in fetch order; identical records count as unchanged. Records without an
    NCT id are kept as-is when they come from the store and skipped when they
    come from the fetch.
    """
    merged: list[dict] = []
    position: dict[str, int] = {}
    for study in existing:
        nct = study_nct(study)
        if nct is None:
            merged.append(study)
            continue
        if nct in position:
            continue  # drop duplicate ids already in the store
        position[nct] = len(merged)
        merged.append(study)

    report = MergeReport(fetched=len(fetched))
    for study in fetched:
        nct = study_nct(study)
        if nct is None:
            report.skipped += 1
            continue
        if nct in position:
            if merged[position[nct]] == study:
                report.unchanged += 1
            else:
                merged[position[nct]] = study
                report.updated += 1
        else:
            position[nct] = len(merged)
            merged.append(study)
            report.appended += 1
    return merged, report


# ---------------------------------------------------------------------------
# Fetching
# ---------------------------------------------------------------------------


def update_filter(since: str) -> str:
    """The verified v2 advanced filter for studies updated on/after ``since``."""
    return f"AREA[LastUpdatePostDate]RANGE[{since},MAX]"


def _get_json(url: str, retries: int, sleep, opener) -> dict:
    last_error: Exception | None = None
    for attempt in range(retries):
        try:
            with opener(url, timeout=60) as response:
                return json.load(response)
        except urllib.error.HTTPError as exc:
            last_error = exc
            if (exc.code < 500 and exc.code != 429) or attempt == retries - 1:
                raise
        except urllib.error.URLError as exc:
            last_error = exc
            if attempt == retries - 1:
                raise
        sleep(2**attempt)
    assert last_error is not None
    raise last_error


def fetch_updates(
    since: str,
    *,
    base: str = BASE_URL,
    page_size: int = PAGE_SIZE,
    retries: int = RETRIES,
    sleep=time.sleep,
    opener=urllib.request.urlopen,
) -> list[dict]:
    """Fetch every study updated on/after ``since``, paging through the API."""
    studies: list[dict] = []
    token: str | None = None
    total: int | None = None
    while True:
        params = {
            "filter.advanced": update_filter(since),
            "pageSize": str(page_size),
            "countTotal": "true",
        }
        if token:
            params["pageToken"] = token
        url = base + "?" + urllib.parse.urlencode(params)
        data = _get_json(url, retries, sleep, opener)
        if total is None and isinstance(data.get("totalCount"), int):
            total = data["totalCount"]
            print(f"registry reports {total} studies updated since {since}", flush=True)
        page = data.get("studies") or []
        studies.extend(page)
        token = data.get("nextPageToken")
        print(f"fetched {len(studies)} studies", flush=True)
        if not token or not page:
            break
    return studies


# ---------------------------------------------------------------------------
# Raw store and manifest
# ---------------------------------------------------------------------------


def read_jsonl(path: Path) -> list[dict]:
    studies: list[dict] = []
    with open(path, encoding="utf-8") as handle:
        for line_number, line in enumerate(handle, 1):
            line = line.strip()
            if not line:
                continue
            try:
                studies.append(json.loads(line))
            except json.JSONDecodeError as exc:
                raise SystemExit(
                    f"error: {path}:{line_number}: invalid JSON ({exc})"
                ) from exc
    return studies


def write_jsonl(path: Path, studies: list[dict]) -> None:
    """Write the whole store atomically (tmp file plus rename)."""
    tmp = path.with_name(path.name + ".tmp")
    with open(tmp, "w", encoding="utf-8", newline="\n") as handle:
        handle.writelines(
            json.dumps(study, ensure_ascii=False) + "\n" for study in studies
        )
    os.replace(tmp, path)


def _read_json(path: Path) -> dict:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise SystemExit(f"error: cannot read {path}: {exc}") from exc
    return value if isinstance(value, dict) else {}


def _markers(manifest: dict) -> list[str]:
    markers = []
    for key in ("snapshot_date", "last_update_post_date", "last_refresh"):
        value = manifest.get(key)
        if isinstance(value, str) and value:
            markers.append(value[:10])
    return markers


@dataclass
class StoreLayout:
    """Where the raw JSONL lives and which snapshot markers it carries."""

    raw_path: Path
    raw_manifest: Path
    parsed_manifest: Path | None
    markers: list[str]

    def default_since(self) -> str | None:
        """Most recent snapshot marker, or ``None`` when there is none."""
        return max(self.markers) if self.markers else None


def _resolve_raw_input(manifest: dict) -> Path:
    input_info = manifest.get("input") or {}
    name = input_info.get("file") if isinstance(input_info, dict) else None
    if not isinstance(name, str) or not name:
        raise SystemExit("error: the parsed manifest names no input file; pass --raw")
    candidates = [Path(name), REPO_ROOT / DEFAULT_RAW_DIR / Path(name).name]
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise SystemExit(f"error: raw input {name!r} not found; pass --raw")


def resolve_store(store: Path, raw_override: Path | None = None) -> StoreLayout:
    """Classify ``--store`` as a parsed store, a raw JSONL file or a JSONL dir."""
    if store.is_file():
        if store.suffix != ".jsonl":
            raise SystemExit(f"error: {store} is not a JSONL file")
        manifest = store.with_suffix(".manifest.json")
        markers = _markers(_read_json(manifest)) if manifest.is_file() else []
        return StoreLayout(store, manifest, None, markers)

    if not store.is_dir():
        raise SystemExit(f"error: store not found: {store}")

    parsed_manifest = store / "manifest.json"
    if parsed_manifest.is_file() and (store / "docs.jsonl.zst").is_file():
        manifest = _read_json(parsed_manifest)
        raw_path = raw_override or _resolve_raw_input(manifest)
        raw_manifest = raw_path.with_suffix(".manifest.json")
        markers = _markers(manifest)
        if raw_manifest.is_file():
            markers += _markers(_read_json(raw_manifest))
        return StoreLayout(raw_path, raw_manifest, parsed_manifest, markers)

    jsonl_files = sorted(store.glob("*.jsonl"))
    if len(jsonl_files) == 1:
        path = jsonl_files[0]
        manifest = path.with_suffix(".manifest.json")
        markers = _markers(_read_json(manifest)) if manifest.is_file() else []
        return StoreLayout(path, manifest, None, markers)

    raise SystemExit(
        f"error: {store} is neither a parsed store (docs.jsonl.zst + manifest.json) "
        "nor a directory with exactly one JSONL file"
    )


def update_manifest(
    path: Path,
    *,
    snapshot: str,
    studies: int,
    fetched: int,
    last_update_post_date: str | None,
) -> dict:
    """Record the new snapshot and refresh markers in the raw manifest."""
    manifest = _read_json(path) if path.is_file() else {}
    manifest["snapshot_date"] = snapshot
    manifest["last_refresh"] = datetime.now(UTC).isoformat(timespec="seconds")
    if last_update_post_date:
        manifest["last_update_post_date"] = last_update_post_date
    manifest["studies"] = studies
    manifest["last_fetched"] = fetched
    manifest.setdefault("source", BASE_URL)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n"
    )
    os.replace(tmp, path)
    return manifest


# ---------------------------------------------------------------------------
# Rebuild
# ---------------------------------------------------------------------------


def next_version(root: Path) -> tuple[str, Path]:
    """Version name and directory after the highest ``vN`` under ``root``."""
    highest = 0
    if root.is_dir():
        for entry in root.iterdir():
            match = VERSION_RE.fullmatch(entry.name)
            if match and entry.is_dir():
                highest = max(highest, int(match.group(1)))
    name = f"v{highest + 1}"
    return name, root / name


def write_pointer(pointer: Path, version: str) -> None:
    """Atomically point the server at ``version``."""
    pointer.parent.mkdir(parents=True, exist_ok=True)
    tmp = pointer.with_name(pointer.name + ".tmp")
    tmp.write_text(version + "\n", encoding="utf-8", newline="\n")
    os.replace(tmp, pointer)


def run_rebuild(
    raw_path: Path,
    snapshot: str,
    *,
    parsed_root: Path = REPO_ROOT / DEFAULT_PARSED_ROOT,
    eligibility_root: Path = REPO_ROOT / DEFAULT_ELIGIBILITY_ROOT,
    index_root: Path = REPO_ROOT / DEFAULT_INDEX_ROOT,
    pointer: Path = REPO_ROOT / DEFAULT_POINTER,
    runner=subprocess.run,
) -> dict[str, str]:
    """Ingest, parse eligibility and build the index into new versions."""
    parsed_name, parsed_dir = next_version(parsed_root)
    eligibility_name, eligibility_dir = next_version(eligibility_root)
    index_name, index_dir = next_version(index_root)

    env = dict(os.environ)
    python_path = str(REPO_ROOT / "python")
    if env.get("PYTHONPATH"):
        python_path = python_path + os.pathsep + env["PYTHONPATH"]
    env["PYTHONPATH"] = python_path

    commands = [
        [
            sys.executable,
            "-m",
            "ingest.cli",
            "--input",
            str(raw_path),
            "--out",
            str(parsed_dir),
            "--snapshot",
            snapshot,
        ],
        [
            sys.executable,
            "-m",
            "eligibility_parser.cli",
            "--input",
            str(parsed_dir),
            "--out",
            str(eligibility_dir),
        ],
        [
            "cargo",
            "run",
            "--release",
            "-p",
            "browspriv-indexer",
            "--bin",
            "build_index",
            "--",
            "--store",
            str(parsed_dir),
            "--out",
            str(index_dir),
        ],
    ]
    for command in commands:
        print("+ " + " ".join(command), flush=True)
        runner(command, cwd=REPO_ROOT, env=env, check=True)
    write_pointer(pointer, index_name)
    return {"parsed": parsed_name, "eligibility": eligibility_name, "index": index_name}


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _validate_date(value: str) -> None:
    try:
        datetime.strptime(value, "%Y-%m-%d")
    except ValueError as exc:
        raise SystemExit(f"error: expected YYYY-MM-DD, got {value!r}") from exc


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="refresh_registry.py",
        description="Incrementally refresh the registry sample and rebuild the index.",
    )
    parser.add_argument(
        "--store",
        default=DEFAULT_STORE,
        help=f"parsed store dir or raw JSONL file/dir (default: {DEFAULT_STORE})",
    )
    parser.add_argument(
        "--raw", help="raw JSONL store to merge into (default: from the manifest)"
    )
    parser.add_argument(
        "--since",
        help="fetch studies updated on/after this date (default: the last snapshot marker)",
    )
    parser.add_argument(
        "--snapshot",
        default=datetime.now(UTC).date().isoformat(),
        help="snapshot date recorded for the rebuilt store (default: today)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="fetch and report the merge plan; write nothing",
    )
    parser.add_argument(
        "--pointer",
        default=str(REPO_ROOT / DEFAULT_POINTER),
        help=f"index pointer file (default: {DEFAULT_POINTER})",
    )
    parser.add_argument("--base-url", default=BASE_URL, help="v2 studies endpoint")
    parser.add_argument(
        "--page-size",
        type=int,
        default=PAGE_SIZE,
        help=f"API page size (default: {PAGE_SIZE})",
    )
    parser.add_argument(
        "--retries",
        type=int,
        default=RETRIES,
        help=f"attempts per page on 5xx/timeouts (default: {RETRIES})",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    layout = resolve_store(Path(args.store), Path(args.raw) if args.raw else None)
    since = args.since or layout.default_since()
    if not since:
        raise SystemExit("error: no snapshot marker found; pass --since YYYY-MM-DD")
    _validate_date(since)
    _validate_date(args.snapshot)

    existing = read_jsonl(layout.raw_path)
    fetched = fetch_updates(
        since, base=args.base_url, page_size=args.page_size, retries=args.retries
    )
    merged, report = merge_studies(existing, fetched)
    print(f"store {layout.raw_path}: {len(existing)} studies before")
    print(f"merge {report.summary()}")

    if args.dry_run:
        print("dry run: no files written, no rebuild")
        return 0

    write_jsonl(layout.raw_path, merged)
    last_update = max(
        (date for study in fetched if (date := study_last_update(study))), default=None
    )
    print(f"wrote {len(merged)} studies -> {layout.raw_path}")

    if not fetched:
        print("no updated studies fetched; skipping the rebuild")
        return 0

    versions = run_rebuild(layout.raw_path, args.snapshot, pointer=Path(args.pointer))
    # Advance the snapshot markers only once the rebuild succeeded and the
    # pointer moved. A failed rebuild leaves the old markers in place, so the
    # next default run fetches the same updates again and retries the rebuild
    # instead of treating the snapshot as already done.
    update_manifest(
        layout.raw_manifest,
        snapshot=args.snapshot,
        studies=len(merged),
        fetched=report.fetched,
        last_update_post_date=last_update,
    )
    print(f"manifest {layout.raw_manifest} -> snapshot {args.snapshot}")
    print(
        f"rebuilt parsed={versions['parsed']} eligibility={versions['eligibility']} "
        f"index={versions['index']}"
    )
    print(f"pointer {args.pointer} -> {versions['index']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
