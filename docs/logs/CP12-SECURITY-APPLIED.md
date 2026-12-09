# CP12 security — applied 2026-12-09

Follow-up to audit debt #2 (open origin, unauthenticated metrics, no headers,
no versioning, no alarms). This file records what actually landed and one
incident caused while applying it.

## Applied

| Item | State | Verification |
|---|---|---|
| Origin ingress restricted to the CloudFront origin-facing prefix list | **live** | `curl http://<instance-ip>:8080/healthz` -> connection refused (`000`); `https://<cloudfront>/api/v1/stats` -> 200 |
| Old `0.0.0.0/0` ingress rule | **destroyed** | full `terraform plan` showed exactly that one destroy before apply |
| CloudFront response headers policy (HSTS 1y, nosniff, Referrer-Policy, CSP) | **live** | `curl -D -` shows all four headers |
| `/metrics` behind the admin token (404 when unconfigured, 401 when wrong) | **live** | origin `/metrics` -> 404, `/api/v1/stats` -> 200 |
| Artifacts bucket versioning + 30-day noncurrent expiry | **live** | apply complete |
| CloudWatch alarms: instance status check, CPU > 80% for 15 min, CloudFront 5xx > 5% for 10 min (us-east-1) | **live** | apply complete |

## Incident: the instance was replaced during the apply

While applying the security resources I used `terraform -target` to avoid
touching compute. That was a mistake: the CloudFront distribution depends on the
compute module's `public_dns` output, so targeting the distribution pulled the
compute module into the plan, and the pending user-data change
(`user_data_replace_on_change = true`) replaced the instance.

- Old instance `i-04dd805830bfdeb83` (IP 3.111.23.137): terminated.
- New instance `i-0ac5378c6f4d51aac` (IP 13.233.80.212): running, SSM-managed.
- Downtime: roughly 10 minutes (504 from CloudFront until the service synced).
- Data loss: none. Index, store and rules are in S3; `browspriv-sync` restored
  them and the service came back healthy.

**Lesson recorded:** do not use `-target` on a stack where the target depends on
a module that carries replace-on-change resources. Plan the full graph and read
the destroy list first. That is what was done for the second apply, which is why
it only added three alarms and removed the one intended rule.

## Post-apply state

- `https://de8925wdxjkxu.cloudfront.net` serves the app and API (200).
- Origin reachable only from CloudFront's prefix list.
- Instance: `i-0ac5378c6f4d51aac`, `13.233.80.212`, eligibility rules v2,
  server binary with `/metrics` auth.
- Remaining gaps (not in this change): origin hop is still HTTP (needs a domain
  and ACM certificate), no log shipping to CloudWatch, no per-key API auth.
