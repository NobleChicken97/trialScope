"""Streaming parser for ClinicalTrials.gov API v2 study JSON.

Reads a JSONL file of API v2 study objects and yields normalized
:class:`ingest.schema.TrialRecord` dicts. Every missing or malformed field is
tolerated; a record is only skipped when it cannot be keyed (no NCT ID) or is a
duplicate NCT ID, and every skip is counted in :class:`ParseStats`. Nothing is
ever dropped silently.
"""

from __future__ import annotations

import calendar
import hashlib
import json
import math
import re
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field

from ingest.schema import (
    MAX_FIELD_CHARS,
    MAX_LOCATIONS_PER_TRIAL,
    MAX_REFERENCES_PER_TRIAL,
    ReferenceRecord,
    TrialLocation,
    TrialRecord,
)

#: How many bad line numbers to keep in the stats report (counts are exact).
MAX_MALFORMED_LINE_SAMPLES = 100

#: Days per age unit. The registry reports eligibility ages as "18 Years",
#: "6 Months", "30 Minutes" and similar; the normalized record stores days.
AGE_UNIT_DAYS: dict[str, float] = {
    "year": 365.25,
    "month": 30.4375,
    "week": 7.0,
    "day": 1.0,
    "hour": 1.0 / 24.0,
    "minute": 1.0 / 1440.0,
}

_DATE_RE = re.compile(r"^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$")
_AGE_RE = re.compile(r"^(\d+(?:\.\d+)?)\s*([A-Za-z]+)$")
_PMID_RE = re.compile(r"^[0-9]+$")


@dataclass
class ParseStats:
    """Counters for everything the parser saw, skipped or truncated."""

    input_lines: int = 0
    blank_lines: int = 0
    records_parsed: int = 0
    malformed_json: int = 0
    malformed_utf8: int = 0
    non_object_records: int = 0
    missing_nct_id: int = 0
    duplicate_nct_id: int = 0
    invalid_dates: int = 0
    invalid_ages: int = 0
    truncated_fields: int = 0
    malformed_line_samples: list[int] = field(default_factory=list)

    def record_bad_line(self, line_no: int) -> None:
        if len(self.malformed_line_samples) < MAX_MALFORMED_LINE_SAMPLES:
            self.malformed_line_samples.append(line_no)

    def to_dict(self) -> dict[str, object]:
        return {
            "input_lines": self.input_lines,
            "blank_lines": self.blank_lines,
            "records_parsed": self.records_parsed,
            "malformed_json": self.malformed_json,
            "malformed_utf8": self.malformed_utf8,
            "non_object_records": self.non_object_records,
            "missing_nct_id": self.missing_nct_id,
            "duplicate_nct_id": self.duplicate_nct_id,
            "invalid_dates": self.invalid_dates,
            "invalid_ages": self.invalid_ages,
            "truncated_fields": self.truncated_fields,
            "malformed_line_samples": list(self.malformed_line_samples),
        }


def _dig(obj: object, *keys: str) -> object:
    """Walk nested dicts, returning None instead of raising on any miss."""
    cur: object = obj
    for key in keys:
        if not isinstance(cur, dict):
            return None
        cur = cur.get(key)
    return cur


def _text(value: object) -> str | None:
    if isinstance(value, str):
        value = value.strip()
        return value or None
    return None


def _cap(value: str, limit: int, stats: ParseStats) -> str:
    if len(value) <= limit:
        return value
    stats.truncated_fields += 1
    return value[:limit]


def _str_list(value: object) -> list[str]:
    if not isinstance(value, list):
        return []
    out: list[str] = []
    for item in value:
        text = _text(item)
        if text is not None:
            out.append(text)
    return out


def parse_partial_date(value: object) -> str | None:
    """Normalize a registry date to ``YYYY``, ``YYYY-MM`` or ``YYYY-MM-DD``.

    Returns None for missing values, wrong types, impossible months/days or
    years outside 1900-2100. Partial dates are valid and keep their precision.
    """
    text = _text(value)
    if text is None:
        return None
    match = _DATE_RE.fullmatch(text)
    if match is None:
        return None
    year = int(match.group(1))
    month = int(match.group(2)) if match.group(2) else None
    day = int(match.group(3)) if match.group(3) else None
    if not 1900 <= year <= 2100:
        return None
    if month is not None and not 1 <= month <= 12:
        return None
    if day is not None:
        if month is None or not 1 <= day <= 31:
            return None
        # Reject impossible day-of-month combinations (e.g. 2020-02-31).
        if day > calendar.monthrange(year, month)[1]:
            return None
    # Canonical zero-padded form, same precision as the input.
    parts = [f"{year:04d}"]
    if month is not None:
        parts.append(f"{month:02d}")
    if day is not None:
        parts.append(f"{day:02d}")
    return "-".join(parts)


def parse_age_days(value: object) -> int | None:
    """Convert a registry age string ("18 Years", "6 Months") to whole days.

    Unit factors are AGE_UNIT_DAYS; the result is rounded half-up. Returns None
    for missing or unknown units (e.g. "N/A").
    """
    text = _text(value)
    if text is None:
        return None
    match = _AGE_RE.fullmatch(text)
    if match is None:
        return None
    unit = match.group(2).lower().rstrip("s")
    factor = AGE_UNIT_DAYS.get(unit)
    if factor is None:
        return None
    # Half-up rounding, so 18 years (6574.5 days) is 6575, not banker's 6574.
    return int(float(match.group(1)) * factor + 0.5)


def _date_field(struct: object, stats: ParseStats) -> str | None:
    raw = _dig(struct, "date")
    parsed = parse_partial_date(raw)
    if parsed is None and _text(raw) is not None:
        stats.invalid_dates += 1
    return parsed


def _age_field(value: object, stats: ParseStats) -> int | None:
    parsed = parse_age_days(value)
    if parsed is None and _text(value) is not None:
        stats.invalid_ages += 1
    return parsed


def _interventions(ps: dict, limit: int, stats: ParseStats) -> list[dict]:
    raw = _dig(ps, "armsInterventionsModule", "interventions")
    if not isinstance(raw, list):
        return []
    out: list[dict] = []
    for item in raw:
        if not isinstance(item, dict):
            continue
        name = _text(item.get("name"))
        if name is None:
            continue
        out.append({"type": _text(item.get("type")), "name": _cap(name, limit, stats)})
    return out


def _arms(ps: dict, limit: int, stats: ParseStats) -> list[dict]:
    raw = _dig(ps, "armsInterventionsModule", "armGroups")
    if not isinstance(raw, list):
        return []
    out: list[dict] = []
    for item in raw:
        if not isinstance(item, dict):
            continue
        label = _text(item.get("label"))
        description = _text(item.get("description"))
        if label is None and description is None:
            continue
        out.append(
            {
                "label": _cap(label, limit, stats) if label else None,
                "type": _text(item.get("type")),
                "description": _cap(description, limit, stats) if description else None,
                "intervention_names": _str_list(item.get("interventionNames")),
            }
        )
    return out


def _outcomes(ps: dict, limit: int, stats: ParseStats) -> list[dict]:
    out: list[dict] = []
    for key, kind in (("primaryOutcomes", "primary"), ("secondaryOutcomes", "secondary")):
        raw = _dig(ps, "outcomesModule", key)
        if not isinstance(raw, list):
            continue
        for item in raw:
            if not isinstance(item, dict):
                continue
            measure = _text(item.get("measure"))
            if measure is None:
                continue
            description = _text(item.get("description"))
            time_frame = _text(item.get("timeFrame"))
            out.append(
                {
                    "kind": kind,
                    "measure": _cap(measure, limit, stats),
                    "description": _cap(description, limit, stats) if description else None,
                    "time_frame": _cap(time_frame, limit, stats) if time_frame else None,
                }
            )
    return out


def _mesh(ds: dict, module_key: str) -> list[dict]:
    raw = _dig(ds, module_key, "meshes")
    if not isinstance(raw, list):
        return []
    out: list[dict] = []
    for item in raw:
        if not isinstance(item, dict):
            continue
        term = _text(item.get("term"))
        if term is None:
            continue
        out.append({"id": _text(item.get("id")), "term": term})
    return out


def _countries(ps: dict) -> list[str]:
    raw = _dig(ps, "contactsLocationsModule", "locations")
    if not isinstance(raw, list):
        return []
    seen: set[str] = set()
    for item in raw:
        if isinstance(item, dict):
            country = _text(item.get("country"))
            if country is not None:
                seen.add(country)
    return sorted(seen)


def _coord(value: object, lo: float, hi: float) -> float | None:
    """One geoPoint coordinate as float, or None when missing/invalid/out of range."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    number = float(value)
    if not math.isfinite(number) or not lo <= number <= hi:
        return None
    return number


def _location_text(value: object, limit: int, stats: ParseStats) -> str:
    text = _text(value)
    if text is None and isinstance(value, int) and not isinstance(value, bool):
        text = str(value)  # a numeric zipcode from a non-API source
    if text is None:
        return ""
    return _cap(text, limit, stats)


def _locations(ps: dict, limit: int, stats: ParseStats) -> list[TrialLocation]:
    """Slim locations from ``contactsLocationsModule.locations``.

    Only facility/city/state/zip/country and ``geoPoint.lat``/``lon`` are read;
    ``contacts`` (names/emails/phones) and any other keys are never copied.
    Blank text normalizes to ``""``; an entry with every text field blank and
    no valid coordinate is skipped. Identical
    (facility, city, state, country, lat, lon) entries dedupe to the first
    occurrence (zip deliberately not in the key). Input order is preserved.
    Over ``MAX_LOCATIONS_PER_TRIAL``: complete-geoPoint entries win first,
    then earliest non-geo entries fill the rest, restored to input order.
    """
    raw = _dig(ps, "contactsLocationsModule", "locations")
    if not isinstance(raw, list):
        return []
    out: list[TrialLocation] = []
    seen: set[tuple[str, str, str, str, float | None, float | None]] = set()
    for item in raw:
        if not isinstance(item, dict):
            continue
        facility = _location_text(item.get("facility"), limit, stats)
        city = _location_text(item.get("city"), limit, stats)
        state = _location_text(item.get("state"), limit, stats)
        zip_code = _location_text(item.get("zip"), limit, stats)
        country = _location_text(item.get("country"), limit, stats)
        geo = item.get("geoPoint")
        lat = _coord(geo.get("lat"), -90.0, 90.0) if isinstance(geo, dict) else None
        lon = _coord(geo.get("lon"), -180.0, 180.0) if isinstance(geo, dict) else None
        if not (facility or city or state or zip_code or country) and lat is None and lon is None:
            continue
        key = (facility, city, state, country, lat, lon)
        if key in seen:
            continue
        seen.add(key)
        out.append(
            {
                "facility": facility,
                "city": city,
                "state": state,
                "zip": zip_code,
                "country": country,
                "lat": lat,
                "lon": lon,
            }
        )
    if len(out) <= MAX_LOCATIONS_PER_TRIAL:
        return out
    indexed = list(enumerate(out))

    def has_geo(loc: TrialLocation) -> bool:
        return loc["lat"] is not None and loc["lon"] is not None

    geo_pairs = [pair for pair in indexed if has_geo(pair[1])]
    chosen = geo_pairs[:MAX_LOCATIONS_PER_TRIAL]
    if len(chosen) < MAX_LOCATIONS_PER_TRIAL:
        chosen += [pair for pair in indexed if not has_geo(pair[1])][
            : MAX_LOCATIONS_PER_TRIAL - len(chosen)
        ]
    chosen.sort(key=lambda pair: pair[0])
    return [loc for _, loc in chosen]


def _references(ps: dict) -> list[ReferenceRecord]:
    """Slim PubMed references from ``referencesModule.references``.

    Only ``pmid`` + ``type`` are read: citation text, ``seeAlsoLinks`` and any
    other registry keys are never copied (identifiers-only posture). An entry
    is kept only when its pmid (trimmed, like every other registry string) is
    a non-empty string of ASCII digits; ``type`` is trimmed and uppercased, or
    ``None`` when absent/blank. Entries dedupe by pmid to the first
    occurrence in registry order, capped at ``MAX_REFERENCES_PER_TRIAL``.
    """
    raw = _dig(ps, "referencesModule", "references")
    if not isinstance(raw, list):
        return []
    out: list[ReferenceRecord] = []
    seen: set[str] = set()
    for item in raw:
        if not isinstance(item, dict):
            continue
        pmid = _text(item.get("pmid"))
        if pmid is None or _PMID_RE.fullmatch(pmid) is None:
            continue
        if pmid in seen:
            continue
        seen.add(pmid)
        ref_type = _text(item.get("type"))
        out.append({"pmid": pmid, "type": ref_type.upper() if ref_type else None})
        if len(out) >= MAX_REFERENCES_PER_TRIAL:
            break
    return out


def _phases(ps: dict) -> str | None:
    phases = _str_list(_dig(ps, "designModule", "phases"))
    if not phases:
        return None
    return ",".join(phase.upper() for phase in phases)


def _enrollment(ps: dict) -> int | None:
    count = _dig(ps, "designModule", "enrollmentInfo", "count")
    if isinstance(count, bool) or not isinstance(count, int) or count < 0:
        return None
    return count


def compute_content_hash(record: TrialRecord) -> str:
    """sha256 of the canonical record JSON, excluding ingest metadata."""
    payload = {
        key: value for key, value in record.items() if key not in ("content_hash", "snapshot_date")
    }
    canonical = json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()


def parse_study(
    raw: object,
    snapshot_date: str,
    stats: ParseStats | None = None,
    max_field_chars: int = MAX_FIELD_CHARS,
) -> TrialRecord | None:
    """Normalize one API v2 study object.

    Returns None (and counts why) when the object is not a dict or has no NCT ID.
    """
    if stats is None:
        stats = ParseStats()
    if not isinstance(raw, dict):
        stats.non_object_records += 1
        return None
    ps = raw.get("protocolSection")
    if not isinstance(ps, dict):
        ps = {}
    ds = raw.get("derivedSection")
    if not isinstance(ds, dict):
        ds = {}

    nct_id = _text(_dig(ps, "identificationModule", "nctId"))
    if nct_id is None:
        stats.missing_nct_id += 1
        return None

    limit = max_field_chars

    def capped(value: object) -> str | None:
        text = _text(value)
        return _cap(text, limit, stats) if text is not None else None

    ident = _dig(ps, "identificationModule")
    desc = _dig(ps, "descriptionModule")
    cond = _dig(ps, "conditionsModule")
    status_mod = _dig(ps, "statusModule")
    design = _dig(ps, "designModule")
    elig = _dig(ps, "eligibilityModule")

    record: TrialRecord = {
        "nct_id": nct_id,
        "brief_title": capped(_dig(ident, "briefTitle")),
        "official_title": capped(_dig(ident, "officialTitle")),
        "summary": capped(_dig(desc, "briefSummary")),
        "description": capped(_dig(desc, "detailedDescription")),
        "conditions": _str_list(_dig(cond, "conditions")),
        "keywords": _str_list(_dig(cond, "keywords")),
        "interventions": _interventions(ps, limit, stats),
        "arms": _arms(ps, limit, stats),
        "outcomes": _outcomes(ps, limit, stats),
        "min_age": _age_field(_dig(elig, "minimumAge"), stats),
        "max_age": _age_field(_dig(elig, "maximumAge"), stats),
        "sex": None,
        "healthy_volunteers": None,
        "eligibility_text": capped(_dig(elig, "eligibilityCriteria")),
        "phase": _phases(ps),
        "status": None,
        "study_type": None,
        "countries": _countries(ps),
        "locations": _locations(ps, limit, stats),
        "start_date": _date_field(_dig(status_mod, "startDateStruct"), stats),
        "completion_date": _date_field(_dig(status_mod, "completionDateStruct"), stats),
        "last_update_date": _date_field(_dig(status_mod, "lastUpdatePostDateStruct"), stats),
        "enrollment": _enrollment(ps),
        "mesh_conditions": _mesh(ds, "conditionBrowseModule"),
        "mesh_interventions": _mesh(ds, "interventionBrowseModule"),
        "references": _references(ps),
        "snapshot_date": snapshot_date,
        "content_hash": "",
    }

    sex = _text(_dig(elig, "sex"))
    record["sex"] = sex.upper() if sex else None
    healthy = _dig(elig, "healthyVolunteers")
    record["healthy_volunteers"] = healthy if isinstance(healthy, bool) else None
    status = _text(_dig(status_mod, "overallStatus"))
    record["status"] = status.upper() if status else None
    study_type = _text(_dig(design, "studyType"))
    record["study_type"] = study_type.upper() if study_type else None

    record["content_hash"] = compute_content_hash(record)
    return record


def parse_file(
    path: str,
    snapshot_date: str,
    stats: ParseStats | None = None,
    max_field_chars: int = MAX_FIELD_CHARS,
) -> Iterator[TrialRecord]:
    """Stream studies from a JSONL file, yielding normalized records.

    Duplicate NCT IDs are dropped after the first occurrence and counted.
    """
    if stats is None:
        stats = ParseStats()
    seen: set[str] = set()
    with open(path, "rb") as fh:
        for line_no, raw_line in enumerate(fh, 1):
            stats.input_lines += 1
            try:
                text = raw_line.decode("utf-8")
            except UnicodeDecodeError:
                stats.malformed_utf8 += 1
                stats.record_bad_line(line_no)
                continue
            text = text.strip()
            if not text:
                stats.blank_lines += 1
                continue
            try:
                obj = json.loads(text)
            except json.JSONDecodeError:
                stats.malformed_json += 1
                stats.record_bad_line(line_no)
                continue
            record = parse_study(obj, snapshot_date, stats, max_field_chars)
            if record is None:
                continue
            if record["nct_id"] in seen:
                stats.duplicate_nct_id += 1
                continue
            seen.add(record["nct_id"])
            stats.records_parsed += 1
            yield record


def parse_studies(
    studies: Iterable[object],
    snapshot_date: str,
    stats: ParseStats | None = None,
    max_field_chars: int = MAX_FIELD_CHARS,
) -> Iterator[TrialRecord]:
    """Stream already-decoded API v2 study objects, yielding normalized records.

    The same normalizer and the same dedupe/counting rules as :func:`parse_file`,
    for callers that page the API in memory and never write raw JSONL to disk.
    ``stats.input_lines`` counts objects seen, so the manifest line count stays
    comparable with a JSONL ingest.
    """
    if stats is None:
        stats = ParseStats()
    seen: set[str] = set()
    for obj in studies:
        stats.input_lines += 1
        record = parse_study(obj, snapshot_date, stats, max_field_chars)
        if record is None:
            continue
        if record["nct_id"] in seen:
            stats.duplicate_nct_id += 1
            continue
        seen.add(record["nct_id"])
        stats.records_parsed += 1
        yield record
