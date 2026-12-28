#!/usr/bin/env python3
"""Public smoke test for a deployed or locally served TrialScope site.

No credentials, no writes beyond one trial read and one de-identified match
request. Run after a deploy, or against the local stack (make local-smoke):

    python scripts/public_smoke.py
    python scripts/public_smoke.py --base https://staging.example

Canonical and Open Graph URLs in the built HTML encode the site origin the
frontend was built for (https://trialscope.noblechicken.me, even while hosted
locally). When --base is a different origin (a local stack, a staging mirror),
pass the build's origin with --origin so those assertions check the HTML
rather than the URL you happen to be hitting:

    python scripts/public_smoke.py --base http://127.0.0.1:3000 \
        --origin https://trialscope.noblechicken.me
"""

from __future__ import annotations

import argparse
import json
import sys
import urllib.error
import urllib.parse
import urllib.request

DEFAULT_BASE = "https://trialscope.noblechicken.me"
SAFETY = "Informational and educational project. Not a medical device and not medical advice."


def request(base: str, path: str, body: dict | None = None) -> tuple[int, str, bytes]:
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(
        base + path,
        data=data,
        headers={
            "Content-Type": "application/json",
            "User-Agent": "trialscope-public-smoke/1.0",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as response:
            return response.status, response.headers.get("content-type", ""), response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.headers.get("content-type", ""), error.read()


def expect(label: str, condition: bool, detail: str = "") -> None:
    if condition:
        print(f"ok   {label}")
        return
    print(f"FAIL {label}{': ' + detail if detail else ''}")
    raise SystemExit(1)


def json_body(payload: bytes) -> dict:
    return json.loads(payload.decode("utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default=DEFAULT_BASE)
    parser.add_argument(
        "--origin",
        default=None,
        help="site origin encoded in the build's canonical/OG URLs (default: --base)",
    )
    args = parser.parse_args()
    base = args.base.rstrip("/")
    origin = (args.origin or base).rstrip("/")

    for path, title_fragment in [
        ("/", "TrialScope"),
        ("/about", "How TrialScope works"),
        ("/glossary", "Glossary of trial and health terms"),
        ("/info", "Data and statistics"),
        ("/match", "TrialScope"),
    ]:
        status, ctype, payload = request(base, path)
        text = payload.decode("utf-8", "replace")
        expect(f"{path} 200 html", status == 200 and "text/html" in ctype, f"{status} {ctype}")
        expect(f"{path} title", title_fragment in text)

    status, _, payload = request(base, "/info")
    info_html = payload.decode("utf-8", "replace")
    expect("info canonical", 'rel="canonical" href="' + origin + '/info"' in info_html)
    expect("info prerendered shell", 'id="root"' in info_html and "Data and statistics" in info_html)

    status, _, payload = request(base, "/glossary")
    html = payload.decode("utf-8", "replace")
    expect("glossary canonical", 'rel="canonical" href="' + origin + '/glossary"' in html)
    expect("glossary og:title", 'property="og:title"' in html and "Glossary of trial" in html)
    expect("glossary og:url", 'property="og:url" content="' + origin + '/glossary"' in html)

    for path, ctype_fragment in [
        ("/robots.txt", "text/plain"),
        ("/sitemap.xml", "xml"),
        ("/site.webmanifest", "json"),
        ("/favicon.svg", "svg"),
        ("/og-image.png", "image/png"),
    ]:
        status, ctype, _ = request(base, path)
        expect(f"{path} 200", status == 200 and ctype_fragment in ctype, f"{status} {ctype}")

    status, ctype, payload = request(base, "/api/v1/stats")
    expect("stats 200 json", status == 200 and "application/json" in ctype, f"{status} {ctype}")
    stats = json_body(payload)
    expect("stats documents", stats.get("documents") == 9000, str(stats.get("documents")))
    expect("stats safety", stats.get("safety") == SAFETY)
    shapes = stats.get("query_shapes", {})
    expect(
        "stats query_shapes",
        shapes.get("total") == sum(bucket["count"] for bucket in shapes.get("buckets", [])),
        str(shapes),
    )
    expect("stats events", set(stats.get("events", {})) == {"trial_views", "match_requests"}, str(stats.get("events")))

    status, ctype, payload = request(base, "/api/v1/search?q=" + urllib.parse.quote("diabetes") + "&k=2")
    expect("search 200 json", status == 200 and "application/json" in ctype, f"{status} {ctype}")
    search = json_body(payload)
    expect("search results", len(search.get("results", [])) >= 1)
    result = search["results"][0]
    expect("search brief", "brief" in result and result["brief"] is not None)
    expect("search brief shape", "start_date" in result["brief"] and "criteria" in result["brief"])

    status, ctype, payload = request(base, "/api/v1/trial/NCT04164030")
    expect("trial 200 json", status == 200 and "application/json" in ctype, f"{status} {ctype}")
    trial = json_body(payload)
    expect("trial id", trial.get("nct_id") == "NCT04164030")
    expect("trial safety", trial.get("safety") == SAFETY)

    status, ctype, payload = request(base, "/api/v1/trial/NCT99999999")
    expect("missing trial 404 json", status == 404 and "application/json" in ctype, f"{status} {ctype}")
    expect("missing trial error", "error" in json_body(payload))

    status, ctype, payload = request(
        base,
        "/api/v1/match",
        {"age_years": 45, "sex": "female", "conditions": ["type 2 diabetes"], "k": 1},
    )
    expect("match 200 json", status == 200 and "application/json" in ctype, f"{status} {ctype}")
    match = json_body(payload)
    expect("match groups", all(key in match for key in ("likely_eligible", "possibly_eligible", "likely_ineligible")))
    expect("match safety", match.get("safety") == SAFETY)

    status, _, _ = request(base, "/api/v1/match", {"age_years": -1})
    expect("invalid match 400", status == 400, str(status))

    print("\npublic smoke: OK")


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except Exception as error:  # noqa: BLE001 - diagnostic tool
        print(f"FAIL unexpected: {error}", file=sys.stderr)
        raise SystemExit(1)
