"""Randomized property tests for the ingest parser and store (stdlib only).

``hypothesis`` is not a dependency of this project, so every property here is
a plain ``random.Random(seed)`` loop with a fixed seed: a failure is always
reproducible and the seed is part of the assertion message.
"""

from __future__ import annotations

import calendar
import io
import json
import random
import re

import pytest
import zstandard as zstd

from ingest import parse, store
from ingest.schema import MAX_LOCATIONS_PER_TRIAL, TrialLocation, TrialRecord

DATE_SHAPE = re.compile(r"^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$")
SCHEMA_KEYS = set(TrialRecord.__annotations__)

UNICODE_POOL = [
    "a",
    "Z",
    "0",
    " ",
    "\t",
    "\n",
    "é",
    "e\u0301",
    "漢",
    "字",
    "😀",
    "\u05d0",  # Hebrew aleph (RTL)
    "\u200f",  # RTL mark
    "Ω",
    "ß",
    "\x00",
    "ｆ",
]

MODULE_KEYS = [
    "protocolSection",
    "derivedSection",
    "identificationModule",
    "statusModule",
    "descriptionModule",
    "conditionsModule",
    "designModule",
    "armsInterventionsModule",
    "outcomesModule",
    "eligibilityModule",
    "contactsLocationsModule",
    "conditionBrowseModule",
    "interventionBrowseModule",
    "nctId",
    "briefTitle",
    "phases",
    "locations",
    "meshes",
    "count",
    "date",
    "minimumAge",
]


def random_unicode_text(rng: random.Random, min_len: int = 0, max_len: int = 40) -> str:
    return "".join(rng.choice(UNICODE_POOL) for _ in range(rng.randint(min_len, max_len)))


@pytest.mark.parametrize("seed", [0, 1, 2])
def test_random_partial_dates_match_the_documented_oracle(seed: int) -> None:
    """Any YYYY[-MM[-DD]] is kept only when it is a real calendar date."""
    rng = random.Random(seed)
    for _ in range(500):
        year = rng.choice(
            [1899, 1900, 1901, 2099, 2100, 2101, rng.randint(0, 9999), rng.randint(1900, 2100)]
        )
        month = rng.choice([None, 0, 1, 2, 12, 13, rng.randint(0, 99)])
        day = rng.choice([None, 0, 1, 28, 29, 30, 31, 32, rng.randint(0, 99)])
        parts = [f"{year:04d}"]
        if month is not None:
            parts.append(f"{month:02d}")
        if day is not None and month is not None:
            parts.append(f"{day:02d}")
        text = "-".join(parts)
        padded = rng.choice(["", " ", "\t"]) + text + rng.choice(["", " ", "\n"])

        if not 1900 <= year <= 2100:
            expected = None
        elif month is None:
            expected = f"{year:04d}"
        elif not 1 <= month <= 12:
            expected = None
        elif day is None:
            expected = f"{year:04d}-{month:02d}"
        elif not 1 <= day <= calendar.monthrange(year, month)[1]:
            expected = None
        else:
            expected = f"{year:04d}-{month:02d}-{day:02d}"

        assert parse.parse_partial_date(padded) == expected, (seed, padded)


def test_partial_date_results_are_canonical_and_idempotent() -> None:
    rng = random.Random(7)
    for _ in range(500):
        text = "".join(rng.choice("0123456789-") for _ in range(rng.randint(0, 12)))
        result = parse.parse_partial_date(text)
        assert result is None or DATE_SHAPE.fullmatch(result), text
        assert parse.parse_partial_date(result) == result
        assert parse.parse_partial_date(rng.choice([None, 42, [], {}, True])) is None


def test_unicode_survives_parse_and_store_round_trip(tmp_path) -> None:
    rng = random.Random(11)
    records = []
    for index in range(60):
        text = random_unicode_text(rng)
        study = {
            "protocolSection": {
                "identificationModule": {
                    "nctId": f"NCT{index:08d}",
                    "briefTitle": text,
                },
                "descriptionModule": {
                    "detailedDescription": text,
                    "briefSummary": text,
                },
                "conditionsModule": {"conditions": [text, text + "x"]},
            }
        }
        record = parse.parse_study(study, "2026-12-06")
        assert record is not None
        expected = text.strip() or None
        assert record["brief_title"] == expected
        assert record["summary"] == expected
        assert record["content_hash"] == parse.compute_content_hash(record)
        # The hash identifies content, not the snapshot it came from.
        again = parse.parse_study(study, "2030-01-01")
        assert again is not None and again["content_hash"] == record["content_hash"]
        records.append(record)

    store.write_store(
        iter(records),
        tmp_path / "store",
        "2026-12-06",
        parse.ParseStats(),
        {"file": "input.jsonl", "bytes": 1, "sha256": "0" * 64},
    )

    docs = tmp_path / "store" / store.DOCS_FILE
    # The docs file is written by a stream writer, so it carries no frame
    # content size: decompress through a stream reader.
    reader = zstd.ZstdDecompressor().stream_reader(io.BytesIO(docs.read_bytes()))
    payload = reader.read()
    lines = payload.decode("utf-8").splitlines()
    assert len(lines) == len(records)
    for line, record in zip(lines, records, strict=True):
        assert json.loads(line) == record

    # Unicode is stored as characters, never \u escapes (JSON still escapes
    # control characters, so only values without them can appear literally).
    for record in records:
        for field in ("brief_title", "summary"):
            value = record[field]
            if value is not None and not any(ord(char) < 0x20 for char in value):
                assert value.encode("utf-8") in payload

    index = json.loads(
        zstd.ZstdDecompressor().decompress((tmp_path / "store" / store.NCT_INDEX_FILE).read_bytes())
    )
    assert index == {record["nct_id"]: position for position, record in enumerate(records)}


def random_nested(rng: random.Random, depth: int = 0) -> object:
    if depth >= 6 or rng.random() < 0.35:
        return rng.choice([None, True, False, 0, 1, -5, 3.5, "", "x", "NCT00000001", [], {}])
    if rng.random() < 0.5:
        return [random_nested(rng, depth + 1) for _ in range(rng.randint(0, 3))]
    return {
        rng.choice(MODULE_KEYS): random_nested(rng, depth + 1) for _ in range(rng.randint(0, 6))
    }


def test_arbitrarily_nested_and_mistyped_studies_never_crash() -> None:
    rng = random.Random(3)
    for _ in range(300):
        raw = random_nested(rng)
        stats = parse.ParseStats()
        record = parse.parse_study(raw, "2026-12-06", stats)
        if record is None:
            assert stats.non_object_records + stats.missing_nct_id == 1
            continue
        assert set(record) == SCHEMA_KEYS
        assert isinstance(record["nct_id"], str) and record["nct_id"]
        assert isinstance(record["conditions"], list)
        assert isinstance(record["interventions"], list)
        assert isinstance(record["arms"], list)
        assert isinstance(record["outcomes"], list)
        assert isinstance(record["countries"], list)
        assert all(isinstance(country, str) for country in record["countries"])
        assert isinstance(record["locations"], list)
        assert len(record["locations"]) <= MAX_LOCATIONS_PER_TRIAL
        for loc in record["locations"]:
            assert set(loc) == set(TrialLocation.__annotations__)
            assert all(
                isinstance(loc[k], str) for k in ("facility", "city", "state", "zip", "country")
            )
            assert loc["lat"] is None or isinstance(loc["lat"], float)
            assert loc["lon"] is None or isinstance(loc["lon"], float)
        assert record["min_age"] is None or isinstance(record["min_age"], int)
        assert record["phase"] is None or isinstance(record["phase"], str)
        assert record["content_hash"] == parse.compute_content_hash(record)

    # Deep nesting elsewhere does not confuse the fixed-path walk.
    deep: dict = {"protocolSection": {"identificationModule": {"nctId": "NCT00000009"}}}
    deep["garbage"] = []
    for _ in range(50):
        deep["garbage"] = {"next": deep["garbage"]}
    record = parse.parse_study(deep, "2026-12-06")
    assert record is not None and record["nct_id"] == "NCT00000009"

    # An NCT id buried below the fixed path is not found; the walk never recurses.
    buried: dict = {"identificationModule": {"nctId": "NCT00000009"}}
    for _ in range(50):
        buried = {"protocolSection": buried}
    assert parse.parse_study(buried, "2026-12-06") is None


def random_study(rng: random.Random, nct_id: str) -> dict:
    """A structurally random but keyed study: every field may be the wrong type."""
    study: dict = {
        "protocolSection": {"identificationModule": {"nctId": nct_id}},
    }
    ps = study["protocolSection"]
    if rng.random() < 0.8:
        ps["identificationModule"]["briefTitle"] = random_unicode_text(rng, 0, 20)
    if rng.random() < 0.6:
        ps["descriptionModule"] = rng.choice(
            [
                {"detailedDescription": random_unicode_text(rng, 0, 200)},
                {"briefSummary": 42},
                ["not", "a", "dict"],
                None,
            ]
        )
    if rng.random() < 0.5:
        ps["conditionsModule"] = rng.choice(
            [{"conditions": ["A", " ", "B"]}, {"conditions": "not-a-list"}, {}]
        )
    if rng.random() < 0.5:
        ps["designModule"] = rng.choice(
            [
                {"phases": ["phase1", "PHASE2"], "enrollmentInfo": {"count": 10}},
                {"phases": [], "enrollmentInfo": {"count": -1}},
                {"studyType": "interventional"},
                {"enrollmentInfo": {"count": True}},
            ]
        )
    if rng.random() < 0.5:
        ps["eligibilityModule"] = rng.choice(
            [
                {"minimumAge": "18 Years", "maximumAge": "6 Months"},
                {"minimumAge": "N/A", "sex": "all", "healthyVolunteers": True},
                {"eligibilityCriteria": random_unicode_text(rng, 0, 100)},
                {"minimumAge": 18},
            ]
        )
    if rng.random() < 0.5:
        ps["statusModule"] = rng.choice(
            [
                {"startDateStruct": {"date": "2020-02-29"}},
                {"startDateStruct": {"date": "2021-02-30"}},
                {"completionDateStruct": {"date": "2024"}},
                {"lastUpdatePostDateStruct": {"date": 20240101}},
            ]
        )
    if rng.random() < 0.4:
        study["derivedSection"] = rng.choice(
            [
                {"conditionBrowseModule": {"meshes": [{"id": "D1", "term": "T"}]}},
                {"interventionBrowseModule": {"meshes": [None, {"term": " "}]}},
                {"conditionBrowseModule": "nope"},
            ]
        )
    if rng.random() < 0.3:
        study["protocolSection"]["contactsLocationsModule"] = {
            "locations": [{"country": "X"}, {"country": "X"}, 5, {"country": "Y"}]
        }
    return study


def test_ten_thousand_record_fuzz_never_crashes_and_accounts_for_every_line(
    tmp_path,
) -> None:
    rng = random.Random(2026)
    lines: list[bytes] = []
    expected = {
        "blank": 0,
        "malformed_utf8": 0,
        "malformed_json": 0,
        "non_object": 0,
        "missing_nct": 0,
        "parsed": 0,
        "duplicate": 0,
    }
    bad_line_numbers: set[int] = set()
    seen: set[str] = set()

    for line_number in range(1, 10_001):
        roll = rng.random()
        if roll < 0.04:
            lines.append(rng.choice([b"\n", b"  \n", b"\t\n"]))
            expected["blank"] += 1
        elif roll < 0.08:
            lines.append(rng.choice([b"\xff\n", b"\x80bad\n", b"\xc3\x28\n"]))
            expected["malformed_utf8"] += 1
            bad_line_numbers.add(line_number)
        elif roll < 0.14:
            lines.append(rng.choice([b'{"protocolSection": \n', b"{broken\n", b"[1,\n"]))
            expected["malformed_json"] += 1
            bad_line_numbers.add(line_number)
        elif roll < 0.20:
            payload = json.dumps(rng.choice([[], [1, 2], 42, "s", None, True]))
            lines.append((payload + "\n").encode())
            expected["non_object"] += 1
        elif roll < 0.30:
            obj = rng.choice(
                [
                    {"protocolSection": {"designModule": {"phases": ["PHASE1"]}}},
                    {"hasResults": True},
                    {"protocolSection": {"identificationModule": {"nctId": "   "}}},
                    [],
                ]
            )
            lines.append((json.dumps(obj) + "\n").encode())
            # A JSON object without a usable NCT id is a missing-id record;
            # only a non-object JSON value is counted as non-object.
            if isinstance(obj, dict):
                expected["missing_nct"] += 1
            else:
                expected["non_object"] += 1
        else:
            if seen and rng.random() < 0.3:
                nct = rng.choice(sorted(seen))
                expected["duplicate"] += 1
            else:
                nct = f"NCT{rng.randint(0, 10**8):08d}"
                while nct in seen:
                    nct = f"NCT{rng.randint(0, 10**8):08d}"
                seen.add(nct)
                expected["parsed"] += 1
            study = random_study(rng, nct)
            lines.append((json.dumps(study, ensure_ascii=False) + "\n").encode())

    path = tmp_path / "fuzz.jsonl"
    path.write_bytes(b"".join(lines))

    stats = parse.ParseStats()
    records = list(parse.parse_file(str(path), "2026-12-06", stats))

    assert stats.input_lines == 10_000
    assert stats.blank_lines == expected["blank"]
    assert stats.malformed_utf8 == expected["malformed_utf8"]
    assert stats.malformed_json == expected["malformed_json"]
    assert stats.non_object_records == expected["non_object"]
    assert stats.missing_nct_id == expected["missing_nct"]
    assert stats.duplicate_nct_id == expected["duplicate"]
    assert stats.records_parsed == expected["parsed"]
    assert len(records) == expected["parsed"]
    # Every record either parses or is counted: no line is lost silently.
    assert stats.input_lines == sum(expected.values())
    assert len({record["nct_id"] for record in records}) == len(records)
    for record in records:
        assert set(record) == SCHEMA_KEYS

    kept = min(len(bad_line_numbers), parse.MAX_MALFORMED_LINE_SAMPLES)
    assert stats.malformed_line_samples == sorted(bad_line_numbers)[:kept]
