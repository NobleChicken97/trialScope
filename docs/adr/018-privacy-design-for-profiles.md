# ADR 018: Privacy design for profiles

- Status: Accepted (CP17, CP21)
- Related: PRD v1.1 section 14, `docs/privacy.md`, `docs/logs/CP17.md`,
  `docs/logs/CP21.md`, `crates/server/src/{matching,rules,logging,rate_limit}.rs`,
  `crates/eligibility/src/profile.rs`, ADR 012

## Context

A patient profile is the most sensitive input in the system: age, sex, conditions,
medications, labs, pregnancy, performance status and free-text notes. PRD 14 requires
that profiles exist only in memory during a request, that no profile text reaches logs,
analytics, caches or error reports, that users are warned not to enter names or
identifiers, that there are no cookies beyond functional ones and no IP storage (or a
salted rotating hash for rate limiting), and that a short privacy page exists.

## Decision

- **Request-scoped value**: the profile is built per request and dropped with it. It is
  never written to disk, analytics, caches or error reports; the match handler does not
  touch the query cache at all.
- **Redacted `Debug`**: `MatchRequest`'s `Debug` prints notes as `[redacted]` and lists
  as lengths only, so a `{:?}` log can never carry profile text.
- **Log whitelist**: one JSON line per request with `ts`, `level`, `msg`, `route`,
  `status`, `took_ms`, `request_id` (plus `trials`/`k` counts for match). Query text,
  profile text, raw paths and peer addresses are never passed to the logger. The match
  audit line is only `match: trials=<n> k=<k> took_ms=<ms>`.
- **Rate limiting keys on the direct peer address** from `ConnectInfo` - never a
  forwarded header - and keeps it in memory only: 4,096 buckets max, idle buckets
  dropped after 60 s, worst-case reset. Nothing survives a restart.
- **No accounts, personalization, tracking or analytics; functional cookies only.**
  The query cache holds result sets only, keyed by index version, normalized query and
  `k` - never profile text.
- **Content warning before input** on match mode ("do not enter names or identifying
  information; profiles are processed in memory and never stored"), plus the privacy
  page and the safety statement on every JSON response.
- **The invariant is tested, not assumed.**

## Evidence

- `routes::tests::match_never_leaks_the_profile_body`: a marker in conditions,
  medications, labs and notes must be absent from the response, the redacted `Debug`,
  the audit line and every file on disk; it also asserts that no file was created or
  changed and that the query cache stayed empty.
- `routes::tests::logs_never_contain_query_or_profile_text`: marker in the search query
  and in the match profile; asserts absence from the captured log buffer and that every
  line parses as JSON with `ts`, `level` and `request_id`.
- CP17 live evidence: server log lines after two profiles contain only counts; grepping
  the log for `breast cancer`, `metformin` and `68 year old` found nothing.
- CP21 redaction test output: `logs_never_contain_query_or_profile_text ... ok`.
- Request caps: 8 KiB match body, 512-character query, 5 s timeout.

## Alternatives

- **Store profiles for history or personalization** (rejected: the product explicitly
  has no accounts and no retention).
- **Log query text for debugging** (rejected: it is user-entered medical text).
- **Hash and persist client IPs** (not needed: in-memory bucket keys suffice; no IP is
  stored).
- **Third-party analytics** (rejected outright).
- **Trust the handlers to avoid logging** (rejected: the whitelist and marker tests
  make it structural).

## Consequences

- No personalization or history, and debugging is harder by design.
- The rate limiter is per process and forgets on restart; behind CloudFront the peer is
  the CloudFront connection, which the deployment documents (the limiter is not a
  substitute for network policy).
- Every new endpoint or log field must preserve the invariant, and the marker tests are
  the regression guard.
- The contact address for privacy questions is still TBD before public deployment.
