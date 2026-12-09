# ADR 002: Bulk download versus API and snapshot pinning

- Status: Accepted (2026-12-06); superseded in part 2026-12-09 - the storage cap was raised to 40GB, so the full snapshot is no longer blocked by disk
- Related: PRD v1.1 sections 4.2, 4.5, 7.1 and 24, `docs/logs/CP1.md`,
  `docs/logs/CP3.md`, `docs/formats.md` section 2, `docs/runbooks/refresh-snapshot.md`,
  `scripts/fetch_registry.sh`, `scripts/fetch_registry_sample.py`, `ATTRIBUTION`

## Context

PRD 7.1 says to prefer the ClinicalTrials.gov bulk download for the full corpus and to
use the API only for incremental refresh experiments, and to pin the snapshot date and
checksum. Two facts constrain that:

- The registry is a living database. The v2 API serves the *current* registry, so
  re-downloading later can produce different bytes (`scripts/fetch_registry.sh` says
  this in its header). A date label alone does not identify what was actually read.
- The storage ledger (PRD 4.2, 16GB hard cap including WSL2 and Docker virtual disks)
  was already above 12.6GB at CP1 before any project data landed. The bulk zip was
  stopped at ~690MB because completing it would push the project over the cap
  (`docs/logs/CP1.md`).

The bulk endpoint was identified as
`GET https://clinicaltrials.gov/api/v2/studies/download?format=json.zip`. Until the zip
fits, development runs on a bounded v2 API sample fetched by
`scripts/fetch_registry_sample.py`: 9,000 studies, 158,641,667 bytes, sha256
`79773b554f7ca66699b69b0efc882796c6d0d7317d8e6912068b2f6e911c2173`
(`docs/logs/CP3.md`).

## Decision

- **Bulk download is the authoritative source for the full corpus.** `scripts/fetch_registry.sh`
  writes a date-named zip (`data/raw/ctg-studies-<date>.json.zip`) and a `.sha256` beside
  it; the checksum, not the date, pins what was used.
- **The bounded API sample is a development stand-in, not the corpus.** It is fetched
  with a hard `--limit`, and the fetch manifest records the count, the total available
  and the source URL. It is attributed in `ATTRIBUTION` as a 9,000-study v2 API sample,
  snapshot date 2026-12-06.
- **Snapshot pinning is layered into every artifact.** The normalized record carries
  `snapshot_date`; `content_hash` is sha256 over the canonical record excluding
  `content_hash` and `snapshot_date`, so it identifies study content independent of the
  snapshot. The store manifest records input file name, bytes, line count and sha256,
  the snapshot date, parser and schema versions, and per-file hashes
  (`docs/formats.md` section 2).
- **A snapshot is immutable once pinned.** Refreshing means downloading a new file,
  keeping the old one, and recording the new date plus SHA-256; the runbook forbids
  overwriting a pinned snapshot.

## Alternatives

- **API only for everything** (rejected for the full corpus): paginated, rate-limited,
  and the bytes drift between fetches, so there is nothing stable to reproduce against.
- **Bulk only** (blocked, not rejected): correct for the corpus, but it stalls every
  downstream checkpoint until the virtual disks are reclaimed. A bounded sample keeps
  the parser, index and evaluation work moving.
- **Unpinned "latest" download**: rejected outright; two runs would not be comparable.
- **Download the full bulk zip and delete the raw file after parsing**: the peak, not
  the steady state, breaks the cap, so this does not help until the WSL/Docker vdisks
  are compacted (a user decision).

## Consequences

- All corpus-level claims are made on a 9,000-study sample until the bulk snapshot
  lands; the README and benchmark pages must say so.
- The bulk zip is a zip of JSON study files, not the JSONL the parser reads; a converter
  is still missing (`docs/runbooks/refresh-snapshot.md`).
- Reproducibility is checksum-based end to end: same input bytes plus the same zstd
  version give byte-identical store outputs (verified 4/4 files at CP3).
- Storage headroom is the gating resource for the full snapshot, and reclaiming it
  requires the user's approval to prune Docker or compact the WSL vdisk.
