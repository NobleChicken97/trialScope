#!/usr/bin/env python3
"""Stream the full ClinicalTrials.gov registry into the compressed store.

The registry is ~615k studies (~1.7 GB per 100k as raw JSONL, ~10 GB total).
Writing that JSONL to disk is not acceptable here, so this pipeline pages the
v2 API and feeds each page straight into the normalizer
(:func:`ingest.parse.parse_studies`) and into an appendable store writer
(:class:`ingest.store.IncrementalStoreWriter`). Peak disk is the store itself.

Crash safety: after every completed page the script checkpoints the next page
token, the documented record count, the docs byte length, the parse counters
and any page failures to ``<out>.progress.json``. A restart with the same
arguments truncates the store back to the last complete page and continues;
nothing is fetched twice and no partial page survives. ``--fresh`` discards
the checkpoint and starts over.

Pagination is a linked list: the next page token only exists in the response of
the page before it, so a page that ultimately fails stops the run at the data
it could not reach. The script still retries with exponential backoff, and on a
repeated failure degrades the page size (same token, smaller page) so a single
oversized or flaky response does not end the run. If every attempt fails, the
checkpoint names the exact token and the run exits 3 - no data is dropped
silently. A blocked run does not finalize the store: it keeps the incremental
docs file and the checkpoint so a rerun with the same arguments resumes from
the failed token and finalizes once the whole range is fetched.

The finished store is rewritten as a single zstd frame by
:func:`ingest.store.finalize_store`, which also rebuilds the NCT lookup and the
stats in the same pass, so downstream readers see the same format the JSONL CLI
produces.

Usage (from the repository root)::

    PYTHONPATH=python .venv/bin/python scripts/ingest_registry_full.py \\
        --out data/parsed/full --snapshot 2026-12-09

Useful flags: ``--limit N`` (stop after N fetched studies), ``--dry-run``
(fetch one page, report the plan, write nothing), ``--fresh`` (ignore a
checkpoint), ``--zstd-level``, ``--page-size``.
"""

from __future__ import annotations

import argparse
import datetime as dt
import gzip
import json
import os
import pathlib
import random
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

from ingest import parse, store
from ingest.schema import MAX_FIELD_CHARS

BASE = "https://clinicaltrials.gov/api/v2/studies"
USER_AGENT = "browsPriv-ingest/1.0 (+https://clinicaltrials.gov/data-api)"
SNAPSHOT_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
PROGRESS_VERSION = 1

#: Retryable HTTP statuses. 400 on a page token is fatal (the cursor is gone).
RETRYABLE_STATUS = {429, 500, 502, 503, 504}
#: Page size floor for the degraded retry (same token, smaller page).
MIN_PAGE_SIZE = 100
#: Free space the store filesystem must keep, in bytes (6 GiB guard).
MIN_FREE_BYTES = 6 * 1024**3


class PageError(Exception):
    """A page could not be fetched after every attempt."""

    def __init__(self, token: str | None, attempts: int, message: str) -> None:
        super().__init__(message)
        self.token = token
        self.attempts = attempts


def peak_rss_kb() -> int | None:
    """VmHWM of this process, the kernel's peak-RSS high-water mark."""
    try:
        with open("/proc/self/status", encoding="ascii") as fh:
            for line in fh:
                if line.startswith("VmHWM:"):
                    return int(line.split()[1])
    except OSError:
        return None
    return None


def free_bytes(path: str | pathlib.Path) -> int:
    """Bytes available on the filesystem holding ``path``."""
    probe = pathlib.Path(path)
    while not probe.exists() and probe != probe.parent:
        probe = probe.parent
    stat = os.statvfs(probe)
    return stat.f_bavail * stat.f_frsize


def human_bytes(size: float) -> str:
    for unit in ("B", "KiB", "MiB", "GiB", "TiB"):
        if size < 1024 or unit == "TiB":
            return f"{size:.1f} {unit}"
        size /= 1024
    raise AssertionError("unreachable")


def build_url(token: str | None, page_size: int) -> str:
    params = {"pageSize": page_size, "countTotal": "true"}
    if token:
        params["pageToken"] = token
    return BASE + "?" + urllib.parse.urlencode(params)


def fetch_page(
    token: str | None,
    page_size: int,
    max_attempts: int,
    timeout: float,
    backoff_base: float,
) -> tuple[list[object], str | None, int | None, int]:
    """Fetch one page with bounded retries.

    Sends ``Accept-Encoding: gzip`` (the API honours it: ~4.6 MB on the wire
    instead of 17.9 MB per 1000-study page) and decompresses in memory.
    Returns ``(studies, next_token, total_count, wire_bytes)``. Raises
    :class:`PageError` when the token is rejected or every attempt failed.
    """
    url = build_url(token, page_size)
    last_error = "unknown error"
    for attempt in range(1, max_attempts + 1):
        try:
            request = urllib.request.Request(
                url, headers={"User-Agent": USER_AGENT, "Accept-Encoding": "gzip"}
            )
            with urllib.request.urlopen(request, timeout=timeout) as response:
                body = response.read()
                encoding = (response.headers.get("Content-Encoding") or "").lower()
            wire_bytes = len(body)
            if encoding == "gzip":
                body = gzip.decompress(body)
            payload = json.loads(body)
            studies = payload.get("studies", [])
            if not isinstance(studies, list):
                raise TypeError("response studies is not a list")
            return (
                studies,
                payload.get("nextPageToken"),
                payload.get("totalCount"),
                wire_bytes,
            )
        except urllib.error.HTTPError as exc:
            if exc.code not in RETRYABLE_STATUS:
                raise PageError(
                    token, attempt, f"HTTP {exc.code} (not retryable)"
                ) from exc
            last_error = f"HTTP {exc.code}"
        except (urllib.error.URLError, TimeoutError, ConnectionError, OSError) as exc:
            last_error = f"{type(exc).__name__}: {exc}"
        except (AttributeError, TypeError, ValueError, gzip.BadGzipFile) as exc:
            last_error = f"bad response body: {exc}"
        wait = min(backoff_base * 2 ** (attempt - 1), 60.0)
        wait += random.uniform(0, wait / 4)
        print(
            f"  page {token or '<start>'} attempt {attempt}/{max_attempts} failed"
            f" ({last_error}); retrying in {wait:.1f}s",
            flush=True,
        )
        time.sleep(wait)
    raise PageError(token, max_attempts, last_error)


def fetch_page_degrading(
    token: str | None,
    page_size: int,
    max_attempts: int,
    timeout: float,
    backoff_base: float,
) -> tuple[list[object], str | None, int | None, int, int]:
    """Fetch a page, halving the size on repeated failure before giving up.

    The page token is a cursor, not an offset, so a smaller page with the same
    token returns the same first studies and a new token: the run continues and
    nothing between the two cursors is skipped.
    """
    size = page_size
    while True:
        try:
            studies, next_token, total, body_bytes = fetch_page(
                token, size, max_attempts, timeout, backoff_base
            )
            return studies, next_token, total, body_bytes, size
        except PageError:
            if size <= MIN_PAGE_SIZE:
                raise
            size = max(MIN_PAGE_SIZE, size // 2)
            print(
                f"  page {token or '<start>'} still failing; retrying with pageSize={size}",
                flush=True,
            )


def checkpoint_path(out: pathlib.Path) -> pathlib.Path:
    return out.parent / (out.name + ".progress.json")


def save_progress(path: pathlib.Path, progress: dict[str, object]) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(
        json.dumps(progress, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    os.replace(tmp, path)


def load_progress(path: pathlib.Path) -> dict[str, object] | None:
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        print(f"warning: ignoring unreadable checkpoint {path}: {exc}", file=sys.stderr)
        return None


def stats_from_dict(data: dict[str, object]) -> parse.ParseStats:
    fields = {name for name in parse.ParseStats.__dataclass_fields__}
    return parse.ParseStats(
        **{key: value for key, value in data.items() if key in fields}
    )


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="ingest_registry_full.py",
        description="Stream the ClinicalTrials.gov v2 registry into a compressed store.",
    )
    parser.add_argument(
        "--out",
        default="data/parsed/full",
        help="output store directory (default: %(default)s)",
    )
    parser.add_argument(
        "--snapshot",
        default=dt.date.today().isoformat(),
        help="registry snapshot date recorded in the manifest (default: today)",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=0,
        help="stop after N fetched studies (0 = the whole registry)",
    )
    parser.add_argument(
        "--page-size",
        type=int,
        default=1000,
        help="studies per API page (default: %(default)s)",
    )
    parser.add_argument(
        "--zstd-level",
        type=int,
        default=store.ZSTD_LEVEL_DEFAULT,
        help="zstd compression level",
    )
    parser.add_argument(
        "--max-field-chars",
        type=int,
        default=MAX_FIELD_CHARS,
        help="documented cap for any single text field",
    )
    parser.add_argument(
        "--max-attempts", type=int, default=6, help="attempts per page before degrading"
    )
    parser.add_argument(
        "--timeout", type=float, default=120.0, help="per-request timeout in seconds"
    )
    parser.add_argument(
        "--backoff-base", type=float, default=2.0, help="first retry delay in seconds"
    )
    parser.add_argument(
        "--fresh",
        action="store_true",
        help="ignore any checkpoint and rebuild the store from the first page",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="fetch one page, report the plan and the parse result, write nothing",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    if not SNAPSHOT_RE.match(args.snapshot):
        print(
            f"error: --snapshot must be YYYY-MM-DD, got {args.snapshot!r}",
            file=sys.stderr,
        )
        return 2
    if args.limit < 0:
        print("error: --limit must be >= 0", file=sys.stderr)
        return 2
    if not 1 <= args.page_size <= 1000:
        print("error: --page-size must be 1..1000", file=sys.stderr)
        return 2
    if not 1 <= args.zstd_level <= 22:
        print("error: --zstd-level must be 1..22", file=sys.stderr)
        return 2
    if args.max_attempts < 1:
        print("error: --max-attempts must be >= 1", file=sys.stderr)
        return 2

    out = pathlib.Path(args.out)
    progress_path = checkpoint_path(out)

    if args.dry_run:
        return dry_run(args)

    available = free_bytes(out.parent if out.parent.exists() else pathlib.Path("."))
    print(f"store filesystem free before the run: {human_bytes(available)}", flush=True)
    if available < MIN_FREE_BYTES:
        print(
            f"error: refusing to start with under {human_bytes(MIN_FREE_BYTES)} free"
            f" on the store filesystem ({human_bytes(available)} available)",
            file=sys.stderr,
        )
        return 9

    writer = store.IncrementalStoreWriter(out, args.zstd_level)
    stats = parse.ParseStats()
    progress = load_progress(progress_path)
    resumed = False
    if progress is not None and not args.fresh:
        mismatch = [
            key
            for key, current in (
                ("out", str(out)),
                ("snapshot", args.snapshot),
                ("limit", args.limit),
                ("page_size", args.page_size),
            )
            if progress.get(key) != current
        ]
        if mismatch:
            print(
                f"error: checkpoint {progress_path} does not match this run"
                f" (differs: {', '.join(mismatch)}); pass --fresh to start over",
                file=sys.stderr,
            )
            return 2
        writer.frames = int(progress.get("docs_frames", 0))
        if not writer.docs_path.is_file():
            print(
                f"error: checkpoint {progress_path} expects {writer.docs_bytes} bytes in"
                f" {writer.docs_path}, which is missing; pass --fresh to start over",
                file=sys.stderr,
            )
            return 2
        try:
            writer.resume(int(progress["docs_bytes"]), int(progress["doc_id"]))
        except (OSError, ValueError) as exc:
            print(
                f"error: cannot resume from {progress_path}: {exc};"
                " pass --fresh to start over",
                file=sys.stderr,
            )
            return 2
        stats = stats_from_dict(progress.get("parse_stats", {}))
        writer.frames = int(progress.get("docs_frames", 0))
        resumed = True
        print(
            f"resuming from checkpoint: page_token={progress.get('page_token')!r}"
            f" pages_done={progress.get('pages_done')} records={writer.doc_id}"
            f" ({human_bytes(writer.docs_bytes)} on disk)",
            flush=True,
        )
    elif progress is not None:
        print(f"--fresh: discarding checkpoint {progress_path}", flush=True)
        writer.reset()
    else:
        writer.reset()

    page_token = progress.get("page_token") if resumed else None
    pages_done = int(progress.get("pages_done", 0)) if resumed else 0
    fetched_studies = int(progress.get("fetched_studies", 0)) if resumed else 0
    raw_bytes = int(progress.get("raw_bytes", 0)) if resumed else 0
    total_count = progress.get("total_count") if resumed else None
    failed_pages: list[dict[str, object]] = (
        list(progress.get("failed_pages", [])) if resumed else []
    )
    done_fetching = bool(progress.get("done_fetching")) if resumed else False

    state: dict[str, object] = {
        "version": PROGRESS_VERSION,
        "out": str(out),
        "snapshot": args.snapshot,
        "limit": args.limit,
        "page_size": args.page_size,
        "page_token": page_token,
        "pages_done": pages_done,
        "fetched_studies": fetched_studies,
        "records": writer.doc_id,
        "doc_id": writer.doc_id,
        "docs_bytes": writer.docs_bytes,
        "docs_frames": writer.frames,
        "raw_bytes": raw_bytes,
        "total_count": total_count,
        "done_fetching": done_fetching,
        "parse_stats": stats.to_dict(),
        "failed_pages": failed_pages,
        "finalized": False,
    }

    started = time.perf_counter()
    blocked: str | None = None

    while not done_fetching:
        if args.limit and fetched_studies >= args.limit:
            print(f"limit reached: {fetched_studies} studies fetched", flush=True)
            break
        want = args.page_size
        if args.limit:
            want = min(want, args.limit - fetched_studies)
        try:
            studies, next_token, page_total, body_bytes, used_size = (
                fetch_page_degrading(
                    page_token, want, args.max_attempts, args.timeout, args.backoff_base
                )
            )
        except PageError as exc:
            failed_pages.append(
                {
                    "token": exc.token,
                    "attempts": exc.attempts,
                    "error": str(exc),
                    "studies_not_fetched": want,
                }
            )
            state["failed_pages"] = failed_pages
            save_progress(progress_path, state)
            blocked = (
                f"page token {exc.token!r} failed after {exc.attempts} attempts ({exc});"
                " pagination is a linked list, so the run cannot advance past it"
            )
            print(f"error: {blocked}", file=sys.stderr, flush=True)
            break

        if total_count is None and isinstance(page_total, int):
            total_count = page_total
            state["total_count"] = total_count
        if used_size != want:
            print(
                f"  page fetched with degraded pageSize={used_size} (wanted {want})",
                flush=True,
            )

        records = list(
            parse.parse_studies(studies, args.snapshot, stats, args.max_field_chars)
        )
        writer.write_page(records)
        fetched_studies += len(studies)
        raw_bytes += body_bytes
        pages_done += 1
        page_token = next_token
        done_fetching = next_token is None or (
            args.limit > 0 and fetched_studies >= args.limit
        )

        state.update(
            {
                "page_token": page_token,
                "pages_done": pages_done,
                "fetched_studies": fetched_studies,
                "records": writer.doc_id,
                "doc_id": writer.doc_id,
                "docs_bytes": writer.docs_bytes,
                "docs_frames": writer.frames,
                "raw_bytes": raw_bytes,
                "total_count": total_count,
                "done_fetching": done_fetching,
                "parse_stats": stats.to_dict(),
            }
        )
        save_progress(progress_path, state)

        if pages_done % 10 == 0 or done_fetching:
            elapsed = time.perf_counter() - started
            total_label = f"/{total_count}" if isinstance(total_count, int) else ""
            print(
                f"pages={pages_done} fetched={fetched_studies}{total_label}"
                f" records={writer.doc_id} docs={human_bytes(writer.docs_bytes)}"
                f" elapsed={elapsed:.0f}s",
                flush=True,
            )

    fetch_elapsed = time.perf_counter() - started
    writer.fsync()

    if blocked is not None:
        state.update(
            {
                "page_token": page_token,
                "pages_done": pages_done,
                "fetched_studies": fetched_studies,
                "records": writer.doc_id,
                "raw_bytes": raw_bytes,
                "parse_stats": stats.to_dict(),
                "failed_pages": failed_pages,
                "blocked": blocked,
            }
        )
        save_progress(progress_path, state)

    print(
        f"fetch complete: {pages_done} pages, {fetched_studies} studies,"
        f" {writer.doc_id} records in {human_bytes(writer.docs_bytes)},"
        f" {fetch_elapsed:.1f}s",
        flush=True,
    )
    print(f"  dropped by normalizer: {stats.to_dict()}", flush=True)
    if failed_pages:
        print(f"  failed pages: {len(failed_pages)}", flush=True)
        for page in failed_pages:
            print(f"    {page}", flush=True)

    if blocked is not None:
        # Never finalize a store known to be missing pages: a manifest and
        # single-frame docs file would look like a complete snapshot. Leave the
        # incremental docs file and the checkpoint (finalized: False, page_token
        # at the failed token) so the next run resumes where this one stopped.
        print(f"INCOMPLETE: {blocked}", file=sys.stderr)
        print(
            f"not finalizing: {out} keeps the incremental store and checkpoint"
            f" {progress_path}; rerun with the same arguments to resume",
            file=sys.stderr,
        )
        return 3

    expected = writer.doc_id
    finalized_at = time.perf_counter()
    try:
        result = store.finalize_store(
            out,
            args.snapshot,
            stats,
            {
                "file": "clinicaltrials.gov/api/v2/studies (streamed, no raw copy)",
                "bytes": raw_bytes,
                "sha256": None,
            },
            args.zstd_level,
            expected_records=expected,
        )
    except (OSError, ValueError) as exc:
        state.update({"error": str(exc), "finalized": False})
        save_progress(progress_path, state)
        print(f"error: cannot finalize the store: {exc}", file=sys.stderr)
        return 1
    finalize_elapsed = time.perf_counter() - finalized_at
    elapsed = time.perf_counter() - started

    studies_available = total_count if isinstance(total_count, int) else None
    unfetched = (
        max(studies_available - fetched_studies, 0)
        if studies_available is not None
        else None
    )
    rss_kb = peak_rss_kb()
    summary = {
        "out": str(out),
        "snapshot": args.snapshot,
        "pages": pages_done,
        "studies_fetched": fetched_studies,
        "studies_available": studies_available,
        "studies_not_fetched": unfetched,
        "records": result.records,
        "duplicate_nct_id": stats.duplicate_nct_id,
        "missing_nct_id": stats.missing_nct_id,
        "malformed_json": stats.malformed_json,
        "failed_pages": failed_pages,
        "raw_bytes": raw_bytes,
        "store_bytes": sum(int(entry["bytes"]) for entry in result.manifest["files"]),
        "docs_bytes": int(result.manifest["files"][0]["bytes"]),  # type: ignore[index]
        "docs_uncompressed_bytes": result.docs_uncompressed_bytes,
        "frames_during_write": writer.frames,
        "fetch_seconds": round(fetch_elapsed, 1),
        "finalize_seconds": round(finalize_elapsed, 1),
        "total_seconds": round(elapsed, 1),
        "peak_rss_kb": rss_kb,
        "blocked": blocked,
    }
    state.update(
        {
            "finalized": True,
            "summary": summary,
            "blocked": blocked,
            "docs_bytes": summary["docs_bytes"],
            "docs_frames": 1,
        }
    )
    save_progress(progress_path, state)

    print(f"store: {human_bytes(summary['store_bytes'])} in {out}")
    for entry in result.manifest["files"]:  # type: ignore[index]
        print(f"  {entry['path']}: {human_bytes(int(entry['bytes']))}")
    print(
        f"time: {elapsed:.1f}s total (fetch+parse {fetch_elapsed:.1f}s,"
        f" finalize {finalize_elapsed:.1f}s), {fetched_studies / elapsed:.0f} studies/s"
    )
    if rss_kb is not None:
        print(f"peak rss: {rss_kb} kB (VmHWM)")
    print("RUN_SUMMARY " + json.dumps(summary, sort_keys=True), flush=True)
    if unfetched and not args.limit and blocked is None:
        print(
            f"warning: {unfetched} studies of the reported total were not fetched"
            " (the registry count can drift while paging)",
            file=sys.stderr,
        )
    return 0


def dry_run(args: argparse.Namespace) -> int:
    """Fetch one page, report the plan and the parse result, write nothing."""
    plan_size = min(args.page_size, args.limit) if args.limit else args.page_size
    try:
        studies, next_token, total, body_bytes = fetch_page(
            None, plan_size, args.max_attempts, args.timeout, args.backoff_base
        )
    except PageError as exc:
        print(f"error: dry-run fetch failed: {exc}", file=sys.stderr)
        return 3
    stats = parse.ParseStats()
    records = list(
        parse.parse_studies(studies, args.snapshot, stats, args.max_field_chars)
    )
    planned = min(total, args.limit) if args.limit and isinstance(total, int) else total
    pages = -(-planned // args.page_size) if isinstance(planned, int) else None
    print(f"totalCount: {total}")
    print(f"planned studies: {planned} over {pages} pages of {args.page_size}")
    print(
        f"first page: {len(studies)} studies, {body_bytes} bytes, next token: {next_token!r}"
    )
    print(f"first page parsed: {len(records)} records, dropped {stats.to_dict()}")
    print(f"would write store: {pathlib.Path(args.out)} (snapshot {args.snapshot})")
    print(f"checkpoint would be: {checkpoint_path(pathlib.Path(args.out))}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
