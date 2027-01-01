#!/usr/bin/env python3
"""Fetch a bounded sample of ClinicalTrials.gov studies via the v2 API.

Full bulk snapshot is blocked by the storage ledger for now; this sample is
enough for parser development and field-size measurements.

Usage: python3 scripts/fetch_registry_sample.py [--limit 10000] [--out PATH]
       [--expected-sha256 HEX] [--expected-count N]
Writes JSONL, one study per line, plus a manifest with the fetch date.
When an expected sha256 and/or count is given, the written file is checked
afterwards and the script exits non-zero (fail closed) on a mismatch.
"""
import argparse
import hashlib
import json
import pathlib
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

BASE = "https://clinicaltrials.gov/api/v2/studies"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--limit", type=int, default=10000)
    ap.add_argument("--out", default="data/raw/sample-10000.jsonl")
    ap.add_argument(
        "--expected-sha256", default=None, help="fail if the written file hashes differently"
    )
    ap.add_argument(
        "--expected-count", type=int, default=None, help="fail if the study count differs"
    )
    args = ap.parse_args()

    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    count = 0
    token = None
    total = None
    with out.open("w", encoding="utf-8") as fh:
        while count < args.limit:
            params = {"pageSize": min(1000, args.limit - count), "countTotal": "true"}
            if token:
                params["pageToken"] = token
            url = BASE + "?" + urllib.parse.urlencode(params)
            data = None
            for attempt in range(5):
                try:
                    with urllib.request.urlopen(url, timeout=60) as resp:
                        data = json.load(resp)
                    break
                except urllib.error.HTTPError as exc:
                    if exc.code < 500 or attempt == 4:
                        raise
                    wait = 2 ** attempt
                    print(f"HTTP {exc.code}; retrying in {wait}s", flush=True)
                    time.sleep(wait)
            if total is None:
                total = data.get("totalCount")
            for study in data.get("studies", []):
                fh.write(json.dumps(study, ensure_ascii=False) + "\n")
                count += 1
            token = data.get("nextPageToken")
            print(f"fetched {count} studies", flush=True)
            if not token:
                break
    manifest = out.with_suffix(".manifest.json")
    manifest.write_text(
        json.dumps(
            {"out": str(out), "studies": count, "total_available": total, "source": BASE},
            indent=2,
        ),
        encoding="utf-8",
    )
    print(f"done: {count} studies -> {out} (registry total {total})")
    if args.expected_count is not None and count != args.expected_count:
        print(
            f"error: expected {args.expected_count} studies, wrote {count} to {out}",
            file=sys.stderr,
        )
        sys.exit(1)
    if args.expected_sha256 is not None:
        digest = hashlib.sha256()
        with out.open("rb") as fh:
            for chunk in iter(lambda: fh.read(1 << 20), b""):
                digest.update(chunk)
        actual_sha256 = digest.hexdigest()
        if actual_sha256 != args.expected_sha256.lower():
            print(
                f"error: sha256 mismatch for {out}: expected "
                f"{args.expected_sha256.lower()}, got {actual_sha256}",
                file=sys.stderr,
            )
            sys.exit(1)
        print(f"sha256 OK: {actual_sha256}")


if __name__ == "__main__":
    main()
