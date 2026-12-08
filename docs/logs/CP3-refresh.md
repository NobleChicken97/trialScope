# CP3 refresh log - incremental registry refresh

Date: 2026-12-08. Status: dry run verified against the live API; tests pass.

## Verified API filter

The v2 API has no `filter.lastUpdatePostDate` parameter - a live request
returns HTTP 400 with `filter.lastUpdatePostDate is unknown parameter`.

The advanced filter works, but the area keyword is required (a bare
`[LastUpdatePostDate]RANGE[...]` is rejected by the query parser):

```sh
curl -sS -G https://clinicaltrials.gov/api/v2/studies \
  --data-urlencode 'filter.advanced=AREA[LastUpdatePostDate]RANGE[2026-12-01,MAX]' \
  --data-urlencode pageSize=1 --data-urlencode countTotal=true
# -> {"totalCount":7023,"studies":[...]}
```

So the refresh uses:

```
filter.advanced=AREA[LastUpdatePostDate]RANGE[<since>,MAX]
```

## What was built

- `scripts/refresh_registry.py` - incremental refresh. `--store` accepts a
  parsed store (`data/parsed/v1`), a raw JSONL file or a JSONL directory;
  `--since` defaults to the newest snapshot marker (parsed manifest
  `snapshot_date`, raw manifest `snapshot_date`/`last_update_post_date`);
  `--snapshot` defaults to today (UTC). It pages the API with
  `pageSize=1000`, retries 5xx/429/timeouts with exponential backoff, merges
  by NCT id (updated studies replace in place, new ones append), prints
  fetched/merged/unchanged counts, and unless `--dry-run` writes the merged
  JSONL atomically, updates the raw manifest, then runs ingest ->
  eligibility -> build_index into `vN+1` directories and flips
  `data/indexes/CURRENT` (the old versions stay on disk).
- `scripts/refresh_and_swap.sh` - full run plus `POST /admin/reload`
  (`Authorization: Bearer $BROWS_PRIV_ADMIN_TOKEN`). It health-checks
  `/healthz` before, checks the reload response reports the pointer version,
  health-checks after, and on any failure restores the previous pointer and
  reloads it.
- `python/tests/test_refresh.py` - 10 tests: merge dedupe, updated-replaces,
  new-appends, skipped records, the verified filter string, paging +
  `pageToken`, manifest timestamp update, parsed-store marker resolution,
  dry run writes nothing, a mocked `URLError` leaves the store intact.

## Commands

```sh
# dry run (no writes)
.venv/bin/python scripts/refresh_registry.py \
  --store data/parsed/v1 --since 2026-12-06 --snapshot 2026-12-08 --dry-run

# tests and lint
.venv/bin/python -m pytest python/tests/test_refresh.py -q     # 10 passed
.venv/bin/ruff check scripts/refresh_registry.py python/tests/test_refresh.py

# full refresh + swap (server running, token set)
BROWS_PRIV_ADMIN_TOKEN=... scripts/refresh_and_swap.sh
```

## Dry run on the real data

```
registry reports 2289 studies updated since 2026-12-06
fetched 1000 studies
fetched 2000 studies
fetched 2289 studies
store /root/projects/trialscope/data/raw/sample-10000.jsonl: 9000 studies before
merge fetched=2289 merged=2289 (updated=22 new=2267) unchanged=0 skipped=0
dry run: no files written, no rebuild
```

The raw JSONL and manifest kept their 2026-12-05 mtimes and no
`data/indexes/CURRENT` was created. The high `new` count is expected: the
sample holds 9000 of the registry's studies, so most updated studies were
never in it.

## Rollback drill

`refresh_and_swap.sh` was exercised with a stubbed `curl`/`python` (health
fails right after the reload, pointer was `v2`):

```
== health before ==
== refresh ==
== swap ==
{"index_version":"v3"}
== health after ==
error: health check failed after the swap
rollback: pointer restored to 'v2'
rollback: server reloaded the previous index
script-exit=1
```

## Notes

- The pointer names only the index version. The server's store and rules
  directories are separate config, so a swap is only correct when they
  already point at the matching `data/parsed/vN` / `data/eligibility/vN`.
- A failed fetch happens before any write. A failed rebuild leaves the raw
  store updated but the pointer untouched; rerunning is idempotent.
- If nothing was fetched, the rebuild is skipped (the store is unchanged).
