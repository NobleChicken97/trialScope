"""Normalized trial record schema for the browsPriv ingestion pipeline (v1).

Spec: docs/PRD.md sections 7.1 (ingestion) and 11 (data formats). The record is
the JSONL document stored by :mod:`ingest.store`; every key is always present so
downstream consumers never have to distinguish "absent" from null.

Conventions
-----------
- ``nct_id``: ClinicalTrials.gov identifier, the record key.
- text fields: ``None`` when the registry has no value, never ``""``.
- lists: ``[]`` when empty, never ``None``.
- dates (``start_date``, ``completion_date``, ``last_update_date``): partial ISO
  8601 as the registry reports them, one of ``YYYY``, ``YYYY-MM`` or
  ``YYYY-MM-DD``; ``None`` if absent or unparseable.
- ``min_age`` / ``max_age``: eligibility age bounds in whole days (the PRD
  attribute columns store age in days), ``None`` when the registry gives none.
- ``phase``: comma-joined registry phase codes in registry order, e.g.
  ``"PHASE1,PHASE2"`` or ``"NA"``; ``None`` when absent.
- ``content_hash``: sha256 over the canonical JSON of the record excluding
  ``content_hash`` and ``snapshot_date``, so the hash identifies the study
  content and not the snapshot it was ingested from.
- ``locations``: slim trial-site locations (facility/city/state/zip/country
  plus optional ``lat``/``lon`` geoPoint), in registry order, deduped and
  capped at ``MAX_LOCATIONS_PER_TRIAL``. Contact names, emails and phones from
  the registry are never ingested. ``countries`` stays the sorted distinct
  country list derived from *all* raw locations (compat, unaffected by the cap).
- ``references``: PubMed identifiers from ``referencesModule.references`` as
  ``{"pmid", "type"}`` pairs only (digits-only pmid, registry type or ``None``),
  in registry order, deduped by pmid and capped at
  ``MAX_REFERENCES_PER_TRIAL``. Citation text and ``seeAlsoLinks`` are never
  ingested; entries without a valid pmid are dropped.
"""

from typing import TypedDict

#: Version of this record schema; bump on any breaking field change.
#: 1.1.0 adds the backward-compatible ``locations`` field; 1.2.0 adds the
#: backward-compatible ``references`` field (pmid + type only). Tolerant
#: readers that ignore unknown keys (the Rust server/indexer read records as
#: generic JSON) are unaffected, and the store file format stays
#: ``FORMAT_VERSION`` 1.
SCHEMA_VERSION = "1.2.0"

#: Version of the parser/normalizer that produced a store; recorded in the manifest.
#: 1.1.0 extracts slim ``locations`` (no contacts) alongside ``countries``;
#: 1.2.0 extracts slim ``references`` (pmid + type, citation text dropped).
PARSER_VERSION = "1.2.0"

#: Cap on ``locations`` kept per trial. Raw registries have a long tail (the
#: 9k demo sample tops out above 2400 sites for one trial), so the cap bounds
#: record size: entries with a complete geoPoint are kept first (in input
#: order), remaining slots fill with the earliest non-geo entries, and the
#: kept entries are restored to input order. ``countries`` is derived from
#: all raw locations before this cap, so the cap never shrinks it.
MAX_LOCATIONS_PER_TRIAL = 50

#: Cap on ``references`` kept per trial. The 9k demo sample tops out at 134 raw
#: reference entries for one trial; keeping the first 50 deduped entries (by
#: pmid, in registry order) bounds record size while preserving every pmid the
#: evidence panel needs for typical records.
MAX_REFERENCES_PER_TRIAL = 50

#: Documented cap for any single text field. Real registry records top out
#: around 32k characters (detailed description) and 15k (eligibility criteria);
#: this cap only guards against pathological input. Truncated fields are counted
#: in the stats report, never dropped silently.
MAX_FIELD_CHARS = 1_000_000


class InterventionRecord(TypedDict):
    type: str | None
    name: str


class ArmGroupRecord(TypedDict):
    label: str | None
    type: str | None
    description: str | None
    intervention_names: list[str]


class OutcomeRecord(TypedDict):
    #: "primary" or "secondary".
    kind: str
    measure: str | None
    description: str | None
    time_frame: str | None


class MeshTermRecord(TypedDict):
    id: str | None
    term: str


class ReferenceRecord(TypedDict):
    """One PubMed reference identifier. ``type`` is the registry type
    (e.g. ``"BACKGROUND"``/``"RESULT"``/``"DERIVED"``) or ``None``."""

    pmid: str
    type: str | None


class TrialLocation(TypedDict):
    """One slim trial site. Blank text fields are ``""`` (never ``None``);
    ``lat``/``lon`` are ``None`` when the registry geoPoint is absent/invalid."""

    facility: str
    city: str
    state: str
    zip: str
    country: str
    lat: float | None
    lon: float | None


class TrialRecord(TypedDict):
    nct_id: str
    brief_title: str | None
    official_title: str | None
    #: Brief summary from the registry.
    summary: str | None
    #: Detailed description from the registry.
    description: str | None
    conditions: list[str]
    keywords: list[str]
    interventions: list[InterventionRecord]
    arms: list[ArmGroupRecord]
    outcomes: list[OutcomeRecord]
    #: Structured eligibility fields.
    min_age: int | None
    max_age: int | None
    sex: str | None
    healthy_volunteers: bool | None
    eligibility_text: str | None
    phase: str | None
    status: str | None
    study_type: str | None
    countries: list[str]
    locations: list[TrialLocation]
    start_date: str | None
    completion_date: str | None
    last_update_date: str | None
    enrollment: int | None
    mesh_conditions: list[MeshTermRecord]
    mesh_interventions: list[MeshTermRecord]
    references: list[ReferenceRecord]
    #: Ingestion metadata.
    snapshot_date: str
    content_hash: str
