# Privacy

browsPriv is built so that there is almost nothing to collect: no accounts, no
tracking, and patient profiles that never leave memory. This page states what
the code does and how it is tested; docs/safety.md is the policy.

## Patient profiles

- A profile (age, sex, conditions, medications, labs, performance status,
  pregnancy, free-text notes) exists **in memory only**, for the duration of
  one request. It is never written to logs, analytics, caches, error reports or
  disk.
- `MatchRequest`'s `Debug` output is redacted: notes print as `[redacted]` and
  lists print lengths only, so a debug log cannot carry profile text.
- The only log line per match request is an audit line with counts:
  `match: trials=<n> k=<k> took_ms=<ms>`.
- Tested: `routes::tests::match_never_leaks_the_profile_body` sends a marker in
  conditions, medications, labs and notes, then asserts it is absent from the
  response, the `Debug` output, the audit line and every file on disk, and that
  no file was created or changed and the query cache stayed empty.

## Logs

- Logs are single-line JSON with `ts`, `level`, `msg`, `route`, `status`,
  `took_ms`, `request_id` (plus counts for match). Query text, profile text,
  raw paths and peer addresses are never passed to the logger.
- Tested: `routes::tests::logs_never_contain_query_or_profile_text` sends a
  marker in the search query and in the match profile, then asserts it is
  absent from the captured log buffer and that every line parses as JSON.

## Rate limiting

- Requests are limited by a token bucket keyed on the **direct peer address**
  taken from the connection (`ConnectInfo`), never a forwarded header. A
  deployment reachable only through CloudFront may set
  `BROWS_PRIV_TRUSTED_PROXY` so the bucket keys on the CloudFront-set
  `CloudFront-Viewer-Address` header instead (peer address as fallback);
  `X-Forwarded-For` is never trusted in either mode.
- The address is used in memory only: it is never logged and never stored on
  disk. Buckets are capped at 4096 entries; idle buckets are dropped after 60 s,
  and the map is reset in the worst case. Nothing survives a restart.
- `/healthz` and `/metrics` are exempt from limiting.

## What is not collected

- No accounts, personalization, tracking or analytics.
- No cookies beyond functional ones.
- No IP storage on disk.
- The query cache holds result sets only, keyed by index version, normalized
  query and `k` - never profile text.

## What you should not enter

The match page warns before you type: do not enter names, dates of birth or any
other identifying information. The tool is for describing a medical situation,
not a person.

## Data on disk

The only data on disk is public registry data, derived indexes and model files.
There is no user content to retain or delete.

## Contact

TBD - an address for privacy questions, corrections and takedowns will be
published before any public deployment (docs/safety.md section 8).
