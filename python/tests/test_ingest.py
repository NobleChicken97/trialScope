"""Tricky-records tests for the ingestion pipeline (CP3 quality bar).

Run from the repository root::

    PYTHONPATH=python .venv/bin/python -m pytest python/tests -q
"""

from __future__ import annotations

import json

import zstandard as zstd

from ingest import parse, store
from ingest.cli import main
from ingest.schema import MAX_FIELD_CHARS, PARSER_VERSION, TrialRecord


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
    assert record["enrollment"] == 100
    assert record["mesh_conditions"] == [{"id": "D011565", "term": "Psoriasis"}]
    assert record["interventions"] == [{"type": "DRUG", "name": "Drug A"}]
    assert [o["kind"] for o in record["outcomes"]] == ["primary"]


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
