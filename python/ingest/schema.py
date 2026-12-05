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
"""

from typing import TypedDict

#: Version of this record schema; bump on any breaking field change.
SCHEMA_VERSION = "1.0.0"

#: Version of the parser/normalizer that produced a store; recorded in the manifest.
PARSER_VERSION = "1.0.0"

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
    start_date: str | None
    completion_date: str | None
    last_update_date: str | None
    enrollment: int | None
    mesh_conditions: list[MeshTermRecord]
    mesh_interventions: list[MeshTermRecord]
    #: Ingestion metadata.
    snapshot_date: str
    content_hash: str
