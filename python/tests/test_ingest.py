"""Tricky-records tests for the ingestion pipeline (CP3 quality bar).

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m pytest python/tests -q
"""

from __future__ import annotations

import json

import zstandard as zstd

from ingest import parse, store
from ingest.cli import main
from ingest.schema import (
    MAX_FIELD_CHARS,
    MAX_LOCATIONS_PER_TRIAL,
    MAX_REFERENCES_PER_TRIAL,
    PARSER_VERSION,
    SCHEMA_VERSION,
    ReferenceRecord,
    TrialLocation,
    TrialRecord,
)


def make_study(nct_id: str = "NCT00000001") -> dict:
    """A complete, realistic API v2 study object."""
    return {
        "protocolSection": {
            "identificationModule": {
                "nctId": nct_id,
                "briefTitle": "Brief title",
                "officialTitle": "Official title",
            },
            "statusModule": {
                "overallStatus": "RECRUITING",
                "startDateStruct": {"date": "2020-05-15", "type": "ACTUAL"},
                "completionDateStruct": {"date": "2024-12", "type": "ESTIMATED"},
                "lastUpdatePostDateStruct": {"date": "2026-12-04"},
            },
            "descriptionModule": {
                "briefSummary": "Brief summary",
                "detailedDescription": "Detailed description",
            },
            "conditionsModule": {
                "conditions": ["Psoriasis", "Arthritis"],
                "keywords": ["skin", "inflammation"],
            },
            "designModule": {
                "phases": ["PHASE2"],
                "studyType": "INTERVENTIONAL",
                "enrollmentInfo": {"count": 100, "type": "ESTIMATED"},
            },
            "armsInterventionsModule": {
                "interventions": [{"type": "DRUG", "name": "Drug A"}],
                "armGroups": [
                    {
                        "label": "Experimental arm",
                        "type": "EXPERIMENTAL",
                        "description": "Arm description",
                        "interventionNames": ["Drug: Drug A"],
                    }
                ],
            },
            "outcomesModule": {
                "primaryOutcomes": [
                    {"measure": "PASI", "description": "Score", "timeFrame": "12 weeks"}
                ],
                "secondaryOutcomes": [],
            },
            "eligibilityModule": {
                "eligibilityCriteria": "Inclusion Criteria:\n- Adults",
                "minimumAge": "18 Years",
                "maximumAge": "65 Years",
                "sex": "ALL",
                "healthyVolunteers": False,
            },
            "contactsLocationsModule": {
                "locations": [
                    {"country": "United States", "city": "Boston"},
                    {"country": "Germany", "city": "Berlin"},
                    {"country": "United States", "city": "Chicago"},
                ]
            },
        },
        "derivedSection": {
            "conditionBrowseModule": {"meshes": [{"id": "D011565", "term": "Psoriasis"}]},
            "interventionBrowseModule": {"meshes": [{"id": "C000001", "term": "Drug A"}]},
        },
        "hasResults": False,
    }


def write_jsonl(tmp_path, lines) -> str:
    path = tmp_path / "input.jsonl"
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        for line in lines:
            if isinstance(line, str):
                fh.write(line + "\n")
            else:
                fh.write(json.dumps(line, ensure_ascii=False) + "\n")
    return str(path)


def parse_records(path, snapshot="2026-12-06", **kwargs):
    stats = parse.ParseStats()
    records = list(parse.parse_file(path, snapshot, stats, **kwargs))
    return records, stats


def write_store_for(tmp_path, records, name="store", snapshot="2026-12-06", stats=None):
    if stats is None:
        stats = parse.ParseStats()
        stats.input_lines = len(records)
    return store.write_store(
        iter(records),
        tmp_path / name,
        snapshot,
        stats,
        {"file": "input.jsonl", "bytes": 1, "sha256": "0" * 64},
    )


# ---------------------------------------------------------------------------
# parse: missing fields, malformed input, dates, ages, unicode, caps
# ---------------------------------------------------------------------------


def test_minimal_record_has_every_schema_key():
    record = parse.parse_study(
        {"protocolSection": {"identificationModule": {"nctId": "NCT00000001"}}},
        "2026-12-06",
    )
    assert record is not None
    assert set(record) == set(TrialRecord.__annotations__)
    assert record["nct_id"] == "NCT00000001"
    assert record["conditions"] == []
    assert record["brief_title"] is None
    assert record["min_age"] is None
    assert record["snapshot_date"] == "2026-12-06"
    assert len(record["content_hash"]) == 64


def test_missing_protocol_section_is_counted_not_raised():
    stats = parse.ParseStats()
    assert parse.parse_study({}, "2026-12-06", stats) is None
    assert stats.missing_nct_id == 1


def test_non_object_record_is_counted():
    stats = parse.ParseStats()
    assert parse.parse_study([1, 2, 3], "2026-12-06", stats) is None
    assert stats.non_object_records == 1


def test_partial_dates_are_preserved():
    study = make_study()
    study["protocolSection"]["statusModule"]["startDateStruct"]["date"] = "2020-05"
    study["protocolSection"]["statusModule"]["completionDateStruct"]["date"] = "2020"
    record = parse.parse_study(study, "2026-12-06")
    assert record is not None
    assert record["start_date"] == "2020-05"
    assert record["completion_date"] == "2020"
    assert record["last_update_date"] == "2026-12-04"


def test_invalid_date_is_none_and_counted():
    study = make_study()
    study["protocolSection"]["statusModule"]["startDateStruct"]["date"] = "2020-13-40"
    stats = parse.ParseStats()
    record = parse.parse_study(study, "2026-12-06", stats)
    assert record is not None
    assert record["start_date"] is None
    assert stats.invalid_dates == 1


def test_age_units_convert_to_days():
    assert parse.parse_age_days("18 Years") == 6575  # 18 * 365.25, rounded
    assert parse.parse_age_days("6 Months") == 183
    assert parse.parse_age_days("2 Weeks") == 14
    assert parse.parse_age_days("30 Days") == 30
    assert parse.parse_age_days("N/A") is None
    assert parse.parse_age_days(None) is None


def test_unicode_is_preserved():
    study = make_study()
    study["protocolSection"]["identificationModule"]["briefTitle"] = "Μελέτη α-β"
    study["protocolSection"]["descriptionModule"]["briefSummary"] = "心肌梗死的研究"
    record = parse.parse_study(study, "2026-12-06")
    assert record is not None
    assert record["brief_title"] == "Μελέτη α-β"
    assert record["summary"] == "心肌梗死的研究"


def test_long_eligibility_text_is_kept_under_default_cap():
    text = "Inclusion: " + "x" * 100_000
    study = make_study()
    study["protocolSection"]["eligibilityModule"]["eligibilityCriteria"] = text
    record = parse.parse_study(study, "2026-12-06")
    assert record is not None
    assert record["eligibility_text"] == text


def test_absurdly_long_field_is_capped_and_counted():
    text = "y" * 500
    study = make_study()
    study["protocolSection"]["eligibilityModule"]["eligibilityCriteria"] = text
    stats = parse.ParseStats()
    record = parse.parse_study(study, "2026-12-06", stats, max_field_chars=100)
    assert record is not None
    assert record["eligibility_text"] == "y" * 100
    assert stats.truncated_fields == 1


def test_empty_conditions_stays_empty_list():
    study = make_study()
    study["protocolSection"]["conditionsModule"] = {"conditions": []}
    record = parse.parse_study(study, "2026-12-06")
    assert record is not None
    assert record["conditions"] == []


def test_malformed_json_line_is_counted_and_skipped(tmp_path):
    path = write_jsonl(
        tmp_path, [make_study("NCT00000001"), "{not json", make_study("NCT00000002")]
    )
    records, stats = parse_records(path)
    assert [r["nct_id"] for r in records] == ["NCT00000001", "NCT00000002"]
    assert stats.malformed_json == 1
    assert stats.malformed_line_samples == [2]


def test_invalid_utf8_line_is_counted(tmp_path):
    path = tmp_path / "bad.jsonl"
    path.write_bytes(b'{"protocolSection": {}}\n' + b"\xff\xfe not utf8\n")
    records, stats = parse_records(path)
    assert records == []
    assert stats.malformed_utf8 == 1
    assert stats.malformed_line_samples == [2]


def test_duplicate_nct_id_keeps_first_and_counts(tmp_path):
    first = make_study("NCT00000001")
    first["protocolSection"]["identificationModule"]["briefTitle"] = "first"
    second = make_study("NCT00000001")
    second["protocolSection"]["identificationModule"]["briefTitle"] = "second"
    path = write_jsonl(tmp_path, [first, second])
    records, stats = parse_records(path)
    assert len(records) == 1
    assert records[0]["brief_title"] == "first"
    assert stats.duplicate_nct_id == 1


def test_blank_line_is_counted_not_malformed(tmp_path):
    path = write_jsonl(tmp_path, ["", make_study("NCT00000001")])
    records, stats = parse_records(path)
    assert len(records) == 1
    assert stats.blank_lines == 1
    assert stats.malformed_json == 0


def test_content_hash_ignores_snapshot_and_changes_with_content():
    study = make_study()
    a = parse.parse_study(study, "2026-12-06")
    b = parse.parse_study(study, "2025-01-01")
    assert a is not None and b is not None
    assert a["content_hash"] == b["content_hash"]
    changed = make_study()
    changed["protocolSection"]["identificationModule"]["briefTitle"] = "different"
    c = parse.parse_study(changed, "2026-12-06")
    assert c is not None
    assert c["content_hash"] != a["content_hash"]


def test_structured_fields_from_full_study():
    record = parse.parse_study(make_study(), "2026-12-06")
    assert record is not None
    assert record["min_age"] == 6575
    assert record["max_age"] == 23741  # 65 * 365.25 = 23741.25, rounded half-up
    assert record["sex"] == "ALL"
    assert record["healthy_volunteers"] is False
    assert record["phase"] == "PHASE2"
    assert record["status"] == "RECRUITING"
    assert record["study_type"] == "INTERVENTIONAL"
    assert record["countries"] == ["Germany", "United States"]
    assert record["locations"] == [
        {
            "facility": "",
            "city": "Boston",
            "state": "",
            "zip": "",
            "country": "United States",
            "lat": None,
            "lon": None,
        },
        {
            "facility": "",
            "city": "Berlin",
            "state": "",
            "zip": "",
            "country": "Germany",
            "lat": None,
            "lon": None,
        },
        {
            "facility": "",
            "city": "Chicago",
            "state": "",
            "zip": "",
            "country": "United States",
            "lat": None,
            "lon": None,
        },
    ]
    assert record["enrollment"] == 100
    assert record["mesh_conditions"] == [{"id": "D011565", "term": "Psoriasis"}]
    assert record["interventions"] == [{"type": "DRUG", "name": "Drug A"}]
    assert [o["kind"] for o in record["outcomes"]] == ["primary"]


# ---------------------------------------------------------------------------
# locations: slim sites, geoPoint, no contacts, cap, determinism
# ---------------------------------------------------------------------------


def _study_with_locations(locations) -> dict:
    study = make_study()
    study["protocolSection"]["contactsLocationsModule"] = {"locations": locations}
    return study


def test_locations_extracted_without_contacts():
    record = parse.parse_study(
        _study_with_locations(
            [
                {
                    "facility": "AZ Maria Middelares",
                    "city": "Ghent",
                    "state": "Oost-Vlaanderen",
                    "zip": "9000",
                    "country": "Belgium",
                    "status": "NOT_YET_RECRUITING",
                    "geoPoint": {"lat": 51.05, "lon": 3.71667},
                    "contacts": [
                        {
                            "name": "Sentinel Person",
                            "role": "CONTACT",
                            "email": "sentinel-location@example.invalid",
                            "phone": "555-0199-SENTINEL",
                        }
                    ],
                }
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    assert record["locations"] == [
        {
            "facility": "AZ Maria Middelares",
            "city": "Ghent",
            "state": "Oost-Vlaanderen",
            "zip": "9000",
            "country": "Belgium",
            "lat": 51.05,
            "lon": 3.71667,
        }
    ]
    assert set(record["locations"][0]) == set(TrialLocation.__annotations__)
    assert record["countries"] == ["Belgium"]
    blob = json.dumps(record, ensure_ascii=False)
    assert "sentinel-location@example.invalid" not in blob
    assert "555-0199-SENTINEL" not in blob
    assert "Sentinel Person" not in blob
    assert "contacts" not in blob


def test_locations_geo_point_missing_partial_and_invalid_is_none():
    record = parse.parse_study(
        _study_with_locations(
            [
                {"city": "NoGeo", "country": "France"},
                {"city": "LatOnly", "country": "France", "geoPoint": {"lat": 48.85}},
                {
                    "city": "BadTypes",
                    "country": "France",
                    "geoPoint": {"lat": "48.85", "lon": True},
                },
                {
                    "city": "OutOfRange",
                    "country": "France",
                    "geoPoint": {"lat": 91.0, "lon": 181.0},
                },
                {
                    "city": "IntCoords",
                    "country": "France",
                    "geoPoint": {"lat": 48, "lon": 2},
                },
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    by_city = {loc["city"]: loc for loc in record["locations"]}
    assert (by_city["NoGeo"]["lat"], by_city["NoGeo"]["lon"]) == (None, None)
    assert (by_city["LatOnly"]["lat"], by_city["LatOnly"]["lon"]) == (48.85, None)
    assert (by_city["BadTypes"]["lat"], by_city["BadTypes"]["lon"]) == (None, None)
    assert (by_city["OutOfRange"]["lat"], by_city["OutOfRange"]["lon"]) == (None, None)
    assert (by_city["IntCoords"]["lat"], by_city["IntCoords"]["lon"]) == (48.0, 2.0)
    assert isinstance(by_city["IntCoords"]["lat"], float)


def test_locations_missing_or_blank_is_empty_list_and_blank_fields_normalize():
    minimal = parse.parse_study(
        {"protocolSection": {"identificationModule": {"nctId": "NCT00000001"}}},
        "2026-12-06",
    )
    assert minimal is not None and minimal["locations"] == []

    record = parse.parse_study(
        _study_with_locations(
            [
                {"facility": "  ", "city": "", "country": "  "},
                {"city": "  Lyon ", "country": "France"},
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    assert record["locations"] == [
        {
            "facility": "",
            "city": "Lyon",
            "state": "",
            "zip": "",
            "country": "France",
            "lat": None,
            "lon": None,
        }
    ]


def test_locations_dedupe_keeps_first_in_input_order():
    record = parse.parse_study(
        _study_with_locations(
            [
                {
                    "facility": "Site A",
                    "city": "Ghent",
                    "state": "OV",
                    "zip": "9000",
                    "country": "Belgium",
                    "geoPoint": {"lat": 51.05, "lon": 3.71667},
                },
                {"facility": "Site B", "city": "Bruges", "country": "Belgium"},
                {
                    "facility": "Site A",
                    "city": "Ghent",
                    "state": "OV",
                    "zip": "9050",
                    "country": "Belgium",
                    "geoPoint": {"lat": 51.05, "lon": 3.71667},
                },
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    assert [loc["facility"] for loc in record["locations"]] == ["Site A", "Site B"]
    assert record["locations"][0]["zip"] == "9000"  # first occurrence wins
    assert record["countries"] == ["Belgium"]


def test_locations_cap_prefers_geo_and_countries_uses_all_raw():
    non_geo = [{"city": f"N{i:02d}", "country": "France" if i == 0 else "Spain"} for i in range(55)]
    geo = [
        {"city": f"G{i:02d}", "country": "France", "geoPoint": {"lat": 40.0 + i, "lon": 3.0}}
        for i in range(10)
    ]
    record = parse.parse_study(_study_with_locations(non_geo + geo), "2026-12-06")
    assert record is not None
    assert MAX_LOCATIONS_PER_TRIAL == 50
    assert len(record["locations"]) == MAX_LOCATIONS_PER_TRIAL
    cities = [loc["city"] for loc in record["locations"]]
    # All 10 geo entries kept, earliest 40 non-geo fill, input order restored.
    assert cities == [f"N{i:02d}" for i in range(40)] + [f"G{i:02d}" for i in range(10)]
    # countries derives from all raw locations, not the capped list.
    assert record["countries"] == ["France", "Spain"]


def test_locations_cap_with_only_geo_keeps_first_50():
    geo = [
        {"city": f"G{i:03d}", "country": "France", "geoPoint": {"lat": 40.0, "lon": 3.0}}
        for i in range(60)
    ]
    record = parse.parse_study(_study_with_locations(geo), "2026-12-06")
    assert record is not None
    assert [loc["city"] for loc in record["locations"]] == [f"G{i:03d}" for i in range(50)]


def test_locations_determinism_and_content_hash():
    study = _study_with_locations(
        [
            {
                "facility": "Site A",
                "city": "Ghent",
                "country": "Belgium",
                "geoPoint": {"lat": 51.05, "lon": 3.71667},
            }
        ]
    )
    a = parse.parse_study(study, "2026-12-06")
    b = parse.parse_study(study, "2026-12-06")
    assert a is not None and b is not None
    assert a == b
    assert a["content_hash"] == b["content_hash"]
    moved = _study_with_locations(
        [
            {
                "facility": "Site A",
                "city": "Ghent",
                "country": "Belgium",
                "geoPoint": {"lat": 51.06, "lon": 3.71667},
            }
        ]
    )
    c = parse.parse_study(moved, "2026-12-06")
    assert c is not None and c["content_hash"] != a["content_hash"]


# ---------------------------------------------------------------------------
# references: pmid + type only, no citation, dedupe, cap
# ---------------------------------------------------------------------------


def _study_with_references(references, **module_extra) -> dict:
    study = make_study()
    study["protocolSection"]["referencesModule"] = {
        "references": references,
        **module_extra,
    }
    return study


def test_references_extracted_pmid_and_type_only_citation_dropped():
    record = parse.parse_study(
        _study_with_references(
            [
                {
                    "pmid": "28967708",
                    "type": "BACKGROUND",
                    "citation": "Hunt H, Donaldson K SENTINEL-CITATION-TEXT",
                    "retractions": [{"pmid": "999"}],
                },
                {"pmid": "36778595", "type": "  result ", "citation": "A result paper."},
                {"pmid": "37686725", "citation": "No type given."},
                {"pmid": "12345678", "type": "  ", "citation": "Blank type."},
            ],
            seeAlsoLinks=[{"label": "SENTINEL-SEEALSO", "url": "https://example.invalid/x"}],
        ),
        "2026-12-06",
    )
    assert record is not None
    assert record["references"] == [
        {"pmid": "28967708", "type": "BACKGROUND"},
        {"pmid": "36778595", "type": "RESULT"},
        {"pmid": "37686725", "type": None},
        {"pmid": "12345678", "type": None},
    ]
    assert set(record["references"][0]) == set(ReferenceRecord.__annotations__)
    assert all(set(ref) == {"pmid", "type"} for ref in record["references"])
    blob = json.dumps(record, ensure_ascii=False)
    assert "SENTINEL-CITATION-TEXT" not in blob
    assert "citation" not in blob
    assert "SENTINEL-SEEALSO" not in blob
    assert "seeAlsoLinks" not in blob
    assert "retractions" not in blob


def test_references_drop_missing_non_digit_and_non_string_pmids():
    record = parse.parse_study(
        _study_with_references(
            [
                {"type": "BACKGROUND", "citation": "No pmid at all."},
                {"pmid": "", "type": "BACKGROUND"},
                {"pmid": "   ", "type": "BACKGROUND"},
                {"pmid": None, "type": "BACKGROUND"},
                {"pmid": "123abc", "type": "BACKGROUND"},
                {"pmid": "12.3", "type": "RESULT"},
                {"pmid": "-123", "type": "RESULT"},
                {"pmid": "+123", "type": "RESULT"},
                {"pmid": 28967708, "type": "BACKGROUND"},  # int, not a string
                {"pmid": True, "type": "BACKGROUND"},
                {"pmid": "١٢٣", "type": "BACKGROUND"},  # non-ASCII digits
                {"pmid": "²", "type": "BACKGROUND"},  # superscript two, isdigit() but not ASCII
                "not-a-dict",
                None,
                42,
                {"pmid": "  98765  ", "type": "derived"},  # trimmed like other strings
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    assert record["references"] == [{"pmid": "98765", "type": "DERIVED"}]


def test_references_dedupe_keeps_first_and_preserves_order():
    record = parse.parse_study(
        _study_with_references(
            [
                {"pmid": "111", "type": "RESULT"},
                {"pmid": "222", "type": "BACKGROUND"},
                {"pmid": "111", "type": "BACKGROUND"},  # duplicate pmid: first wins
                {"pmid": "333"},
                {"pmid": "222", "type": "DERIVED"},  # duplicate pmid: dropped
            ]
        ),
        "2026-12-06",
    )
    assert record is not None
    assert record["references"] == [
        {"pmid": "111", "type": "RESULT"},
        {"pmid": "222", "type": "BACKGROUND"},
        {"pmid": "333", "type": None},
    ]


def test_references_cap_applied_after_dedupe():
    assert MAX_REFERENCES_PER_TRIAL == 50
    refs = [{"pmid": "1", "type": "BACKGROUND"} for _ in range(5)] + [
        {"pmid": str(2000 + i), "type": "RESULT"} for i in range(55)
    ]
    record = parse.parse_study(_study_with_references(refs), "2026-12-06")
    assert record is not None
    assert len(record["references"]) == MAX_REFERENCES_PER_TRIAL
    assert [ref["pmid"] for ref in record["references"]] == ["1"] + [
        str(2000 + i) for i in range(49)
    ]
    assert record["references"][0] == {"pmid": "1", "type": "BACKGROUND"}


def test_references_missing_or_malformed_module_is_empty_list():
    minimal = parse.parse_study(
        {"protocolSection": {"identificationModule": {"nctId": "NCT00000001"}}},
        "2026-12-06",
    )
    assert minimal is not None and minimal["references"] == []
    assert minimal["references"] is not None

    for module in (None, "bogus", 42, {}, {"references": None}, {"references": "nope"}):
        study = make_study()
        study["protocolSection"]["referencesModule"] = module
        record = parse.parse_study(study, "2026-12-06")
        assert record is not None and record["references"] == [], module


def test_references_determinism_and_content_hash():
    study = _study_with_references(
        [{"pmid": "28967708", "type": "BACKGROUND", "citation": "First wording."}]
    )
    a = parse.parse_study(study, "2026-12-06")
    b = parse.parse_study(study, "2026-12-06")
    assert a is not None and b is not None
    assert a == b
    assert a["content_hash"] == b["content_hash"]

    # Citation text is dropped, so rewording it changes nothing at all.
    reworded = parse.parse_study(
        _study_with_references(
            [{"pmid": "28967708", "type": "BACKGROUND", "citation": "Completely different."}]
        ),
        "2026-12-06",
    )
    assert reworded is not None and reworded == a

    changed = parse.parse_study(
        _study_with_references([{"pmid": "28967709", "type": "BACKGROUND"}]),
        "2026-12-06",
    )
    assert changed is not None and changed["content_hash"] != a["content_hash"]


# ---------------------------------------------------------------------------
# store: layout, manifest, stats, determinism
# ---------------------------------------------------------------------------


def read_zstd_jsonl(path) -> list[dict]:
    dctx = zstd.ZstdDecompressor()
    with open(path, "rb") as fh, dctx.stream_reader(fh) as reader:
        data = reader.read()
    return [json.loads(line) for line in data.decode("utf-8").splitlines()]


def test_store_layout_manifest_and_lookup(tmp_path):
    records = [
        parse.parse_study(make_study("NCT00000002"), "2026-12-06"),
        parse.parse_study(make_study("NCT00000001"), "2026-12-06"),
    ]
    records = [r for r in records if r is not None]
    result = write_store_for(tmp_path, records)
    out = tmp_path / "store"

    assert (out / "docs.jsonl.zst").is_file()
    assert (out / "nct_index.json.zst").is_file()
    assert (out / "stats.json").is_file()
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["snapshot_date"] == "2026-12-06"
    assert manifest["parser_version"] == PARSER_VERSION
    assert manifest["schema_version"] == SCHEMA_VERSION
    assert manifest["format_version"] == store.FORMAT_VERSION == 1
    assert manifest["counts"]["records"] == 2
    assert result.records == 2

    docs = read_zstd_jsonl(out / "docs.jsonl.zst")
    assert [d["nct_id"] for d in docs] == ["NCT00000002", "NCT00000001"]

    index = json.loads(
        zstd.ZstdDecompressor().decompress((out / "nct_index.json.zst").read_bytes())
    )
    assert index == {"NCT00000001": 1, "NCT00000002": 0}

    for entry in manifest["files"]:
        path = out / entry["path"]
        assert path.stat().st_size == entry["bytes"]
        assert store.sha256_file(path) == entry["sha256"]


def test_store_is_byte_identical_on_rerun(tmp_path):
    records = [parse.parse_study(make_study(), "2026-12-06")]
    records = [r for r in records if r is not None]
    write_store_for(tmp_path, records, name="a")
    write_store_for(tmp_path, records, name="b")
    for name in ("docs.jsonl.zst", "nct_index.json.zst", "stats.json", "manifest.json"):
        assert (tmp_path / "a" / name).read_bytes() == (tmp_path / "b" / name).read_bytes()


def test_stats_report_counts_and_missing_rates(tmp_path):
    complete = parse.parse_study(make_study("NCT00000001"), "2026-12-06")
    minimal = parse.parse_study(
        {
            "protocolSection": {
                "identificationModule": {"nctId": "NCT00000002"},
                "statusModule": {"overallStatus": "COMPLETED"},
            }
        },
        "2026-12-06",
    )
    records = [r for r in (complete, minimal) if r is not None]
    result = write_store_for(tmp_path, records)
    stats = result.stats
    assert stats["records"] == 2
    assert stats["status_distribution"] == {"COMPLETED": 1, "RECRUITING": 1}
    assert stats["top_conditions"] == [
        {"condition": "Arthritis", "count": 1},
        {"condition": "Psoriasis", "count": 1},
    ]
    assert stats["missing_field_rates"]["eligibility_text"] == {"missing": 1, "rate": 0.5}
    assert stats["missing_field_rates"]["brief_title"] == {"missing": 1, "rate": 0.5}
    assert stats["max_text_lengths"]["eligibility_text"] == len("Inclusion Criteria:\n- Adults")


def test_store_roundtrips_unicode(tmp_path):
    study = make_study()
    study["protocolSection"]["identificationModule"]["briefTitle"] = "研究 Μελέτη"
    record = parse.parse_study(study, "2026-12-06")
    assert record is not None
    write_store_for(tmp_path, [record])
    docs = read_zstd_jsonl(tmp_path / "store" / "docs.jsonl.zst")
    assert docs[0]["brief_title"] == "研究 Μελέτη"


# ---------------------------------------------------------------------------
# cli
# ---------------------------------------------------------------------------


def test_cli_end_to_end(tmp_path):
    path = write_jsonl(tmp_path, [make_study("NCT00000001"), make_study("NCT00000002")])
    out = tmp_path / "out"
    assert main(["--input", path, "--out", str(out), "--snapshot", "2026-12-06"]) == 0
    manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
    assert manifest["counts"]["records"] == 2
    assert manifest["snapshot_date"] == "2026-12-06"


def test_cli_rejects_bad_snapshot(tmp_path):
    path = write_jsonl(tmp_path, [make_study()])
    assert main(["--input", path, "--out", str(tmp_path / "o"), "--snapshot", "12-06-2026"]) == 2


def test_cli_rejects_missing_input(tmp_path):
    assert (
        main(
            [
                "--input",
                str(tmp_path / "nope.jsonl"),
                "--out",
                str(tmp_path / "o"),
                "--snapshot",
                "2026-12-06",
            ]
        )
        == 2
    )


def test_default_cap_is_documented_limit():
    assert MAX_FIELD_CHARS == 1_000_000
