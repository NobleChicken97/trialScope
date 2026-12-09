# CP12-SECURITY - closing the deployment security gaps (roadmap 0.5.4)

Date: 2026-12-09. Status: **code complete and verified; the Terraform plan is
reviewed below and NOT applied.** Roadmap item 0.5.4, audit debt #2.

Goal: the deployment stops looking like a demo from the outside - the API origin
is no longer open to the internet, CloudFront sends browser security headers,
`/metrics` is not a public endpoint, the artifacts bucket can be rolled back, and
three alarms exist.

## What changed

### 1. API origin: 8080 open to the internet -> CloudFront only

`infra/modules/compute` now looks up the AWS-managed prefix list
`com.amazonaws.global.cloudfront.origin-facing`
(`data "aws_ec2_managed_prefix_list"`) and allows 8080 only from it. That list is
the set of addresses CloudFront connects *from* when it fetches a custom origin,
so the plaintext origin hop still works while a port scan from the internet sees
a closed port.

`var.api_ingress_cidrs` (default `["0.0.0.0/0"]`) is gone, replaced by
`var.operator_debug_cidr` (default `""`, validated as an empty string or an IPv4
CIDR). Setting it to your own `/32` adds one temporary rule for debugging the
origin directly; clear it and re-apply afterwards.

The security-group *description* was deliberately left as the original string:
changing it forces the provider to replace the whole group (AWS has no
update-description API), which is churn without security benefit on a live
instance. The rule descriptions carry the detail instead.

Why this and not TLS at the origin: a certificate needs a domain, and this stack
uses the default `*.cloudfront.net` name with no Route 53 zone. The origin hop
stays HTTP inside the AWS network between CloudFront and one instance; the
browser hop is HTTPS only (`viewer_protocol_policy = "https-only"` on `/api/*`,
`redirect-to-https` on the site). TLS at the origin is a follow-up.

### 2. CloudFront response headers

New `aws_cloudfront_response_headers_policy.site` in `infra/modules/cdn`,
attached to the **default** cache behaviour (the document and `/assets/*`):

| header | value |
|---|---|
| `Strict-Transport-Security` | `max-age=31536000; includeSubDomains` (no `preload`) |
| `X-Content-Type-Options` | `nosniff` |
| `Referrer-Policy` | `strict-origin-when-cross-origin` |
| `Content-Security-Policy` | see below |

CSP as configured:

```
default-src 'self'; base-uri 'self'; object-src 'none'; script-src 'self';
style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self';
frame-ancestors 'none'; form-action 'self'
```

`frame-ancestors 'none'` is the modern replacement for `X-Frame-Options: DENY`,
so no XFO header is sent.

**CSP compatibility with the current Vite build - checked against the deployed
bundle, not assumed:**

- `index.html` (from `s3://browspriv-<ACCOUNT_ID>-staging-site/index.html`) has
  **no inline `<script>`**: one `<script type="module" crossorigin
  src="/assets/index-eCUqPl6N.js">` and one stylesheet link. `script-src 'self'`
  is therefore sufficient.
- `index-CP76MFCU.css` contains **zero** `url(...)` and **zero** `@import`, so no
  external font or image host is needed (`default-src 'self'` covers fonts).
- The JS bundle references only three absolute hosts: `https://clinicaltrials.gov`
  and `https://reactjs.org` (both `<a href>` links, not fetchable resources) and
  `http://www.w3.org` (an SVG namespace string). No `fetch`/`XHR` to a third
  party: every API call is same-origin under `/api`, so `connect-src 'self'` is
  correct.
- `URL.createObjectURL` appears once, used for `<a download>` exports. Blob
  downloads are not governed by `default-src`, so they keep working.
- No `eval`, `new Function`, `new Worker`, `blob:` URLs or `data:image` in the
  bundle. `style-src 'unsafe-inline'` is kept because React writes `style="..."`
  attributes.

### 3. `/metrics` behind the admin token

`crates/server/src/routes.rs`: `metrics_handler` now behaves like
`reload_handler`.

- No `BROWS_PRIV_ADMIN_TOKEN` configured -> **404** with an empty body, so an
  unconfigured deployment does not advertise the endpoint.
- Token configured -> requires the same token as `POST /admin/reload`, accepted
  as `Authorization: Bearer <token>` or `X-Admin-Token`; missing or wrong ->
  **401** with the usual `{error, safety}` JSON.
- `/healthz` stays open and unauthenticated. Both stay exempt from rate limiting
  so a scrape is never `429`.

`docs/api/openapi.yaml` documents the security requirement and the 401/404
responses; `crates/server/tests/openapi_routes.rs` now also asserts that exactly
`/metrics` and `/admin/reload` document a `security:` block, so a future edit
cannot drop authentication silently. Two new unit tests cover the 404 (no token)
and the 401/200 (token) paths.

`docker/prometheus.yml`: the `browspriv-server` job is enabled and sends
`authorization: {type: Bearer, credentials: ${BROWS_PRIV_ADMIN_TOKEN}}`, expanded
from Prometheus's environment (never written to the file). The comment notes the
deployed instance path: no Prometheus there, the scrape is a curl with the token
from an SSM-run cron.

### 4. Artifacts bucket: versioning + 30-day noncurrent expiry

`infra/modules/storage`: `aws_s3_bucket_versioning` (Enabled) plus an
`aws_s3_bucket_lifecycle_configuration` rule that expires noncurrent versions
after 30 days. A mistyped `aws s3 sync --delete` is now recoverable; the history
stays bounded.

### 5. Alarms

New `infra/modules/alarms` (a separate module because `monitoring` owns the log
group that `compute` needs - alarming on the instance from `monitoring` would be a
dependency cycle). Three standard-resolution alarms, $0.30/month:

| alarm | metric | condition |
|---|---|---|
| `<prefix>-instance-status-check` | `AWS/EC2 StatusCheckFailed` (max) | >= 1 for 2 x 1 min; missing data breaches |
| `<prefix>-cpu-high` | `AWS/EC2 CPUUtilization` (avg) | > 80% for 3 x 5 min; missing data is not a breach |
| `<prefix>-cloudfront-5xx-rate` | `AWS/CloudFront 5xxErrorRate` (avg) | > 5% for 2 x 5 min; missing data is not a breach |

CloudFront publishes its metrics **only in us-east-1** (verified with
`aws cloudwatch list-metrics`: `AWS/CloudFront` returns metrics in us-east-1 and
none in ap-south-1), and an alarm action must target an SNS topic in the alarm's
own region, so the 5xx alarm and its topic live in us-east-1 behind a
`aws.us_east_1` provider alias. The 5xx rate is the only live error signal
today: the instance still ships no logs, so a Logs metric filter would never
fire.

Notifications: with `alarm_alert_emails` empty (the default) no SNS resources are
created and the alarms are console-only. Set the list (same pattern as
`budget_alert_emails`) to get an SNS topic per region with email subscriptions.

## Verification run

| check | command | result |
|---|---|---|
| server format | `cargo fmt -p browspriv-server -- --check` | clean |
| server lints | `cargo clippy -p browspriv-server --all-targets` | no warnings |
| server tests | `cargo test -p browspriv-server` | **151 passed, 0 failed** (145 unit + 2 openapi + 1 fuzz + 3 startup) |
| terraform format | `terraform fmt -recursive -check infra` (in the repo, WSL) | clean |
| terraform validate | `terraform -chdir=infra/envs/staging validate` (Windows copy) | `Success! The configuration is valid.` |
| terraform plan | `terraform -chdir=infra/envs/staging plan` (Windows copy) | `Plan: 8 to add, 2 to change, 2 to destroy` |

The plan was produced with Terraform 1.17.2 from a copy of `infra/` on the
Windows host, because the AWS CLI and credentials exist only there and Terraform
in WSL has none. The copy is byte-identical to the repo (`robocopy /E`, excluding
`.terraform`); provider version is the locked 6.75.0. `terraform init` reads the
real S3 backend (`browspriv-tfstate-<ACCOUNT_ID>`, key
`staging/terraform.tfstate`); no apply or state write was performed.

## Plan summary (NOT applied)

```
Plan: 8 to add, 2 to change, 2 to destroy.
```

| action | resource | note |
|---|---|---|
| create | `module.storage.aws_s3_bucket_versioning.artifacts` | |
| create | `module.storage.aws_s3_bucket_lifecycle_configuration.artifacts` | 30-day noncurrent expiry |
| create | `module.compute.aws_vpc_security_group_ingress_rule.cloudfront_api` | prefix-list ingress |
| create | `module.cdn.aws_cloudfront_response_headers_policy.site` | |
| change | `module.cdn.aws_cloudfront_distribution.site` | adds `response_headers_policy_id` on the default behaviour |
| change | `module.cdn.aws_s3_bucket_policy.site` | no-op: the policy JSON is re-sent because the distribution ARN is unknown at plan time |
| create | `module.alarms.aws_cloudwatch_metric_alarm.instance_status` | |
| create | `module.alarms.aws_cloudwatch_metric_alarm.cpu` | |
| create | `module.alarms.aws_cloudwatch_metric_alarm.cloudfront_5xx[0]` | us-east-1 |
| destroy | `module.compute.aws_vpc_security_group_ingress_rule.api["0.0.0.0/0"]` | intended: the open rule goes away |
| replace | `module.compute.aws_instance.server` | **pre-existing drift, see below** |

### The one destructive change is not from this work

The plan replaces the instance, and that is expected drift recorded in CP12
("Problems hit and fixed" #1): the live instance's user data still says
`apt-get install -y curl unzip awscli` (no installation candidate on this AMI) and
`--rules .../eligibility/v1`, while the template in the repo installs `aws-cli`
from snap and points at `eligibility/v2`. `user_data_replace_on_change = true`
turns that difference into a replacement. Any `terraform apply` would do this,
with or without this change.

Consequences to schedule deliberately:

- a **new instance id and public IP**; `module.cdn` picks up the new DNS name in
  the same apply, so CloudFront keeps working, but the API answers 502 from the
  moment the old instance is terminated until the artifacts are synced onto the
  new one (the service is enabled at boot but its `ExecStartPre` fails until
  `/srv/browspriv/bin/browspriv-server` exists);
- the bucket policy and the `/api/*` cache behaviour show up as "unknown" in the
  plan because the instance DNS is only known after apply; apply-time evaluation
  re-renders them unchanged (no behaviour is actually removed - a distribution
  update is atomic);
- the artifacts bucket already holds `eligibility/v2`, `indexes/`, `parsed/` and
  `bin/browspriv-server`, so the rebuild has what it needs (checked with
  `aws s3 ls`).

If a rebuild is not wanted right now, apply only the non-instance resources with
the target list below and leave the replacement for a maintenance window. The
`0.0.0.0/0` rule cannot be targeted for destruction (a resource removed from
configuration has no target address), so it would stay open until the full apply.

## Exact apply command (for approval)

Run in WSL, where the repository and Terraform 1.13.4 live, with credentials in
the environment:

```bash
export AWS_PROFILE=arpan AWS_REGION=ap-south-1
cd /root/projects/trialscope/infra/envs/staging
terraform init -input=false
terraform plan -out=cp12-security.tfplan   # must print 8 to add, 2 to change, 2 to destroy
terraform apply cp12-security.tfplan
```

Targeted variant, if the instance rebuild is deferred (note: the open `0.0.0.0/0`
ingress rule is **not** closed by this variant):

```bash
terraform apply \
  -target=module.storage.aws_s3_bucket_versioning.artifacts \
  -target=module.storage.aws_s3_bucket_lifecycle_configuration.artifacts \
  -target=module.compute.aws_vpc_security_group_ingress_rule.cloudfront_api \
  -target=module.cdn.aws_cloudfront_response_headers_policy.site \
  -target=module.cdn.aws_cloudfront_distribution.site \
  -target=module.alarms
```

## After the apply

If the instance was replaced, sync the artifacts and start the service (SSM, no
SSH), substituting the new instance id from `terraform output instance_id`:

```bash
aws ssm send-command --profile arpan --region ap-south-1 \
  --instance-ids <new-instance-id> \
  --document-name AWS-RunShellScript \
  --parameters 'commands=["/usr/local/bin/browspriv-sync"]' \
  --query 'Command.CommandId' --output text
```

Then verify, in order:

```bash
# 1. the site and API still work through CloudFront
curl -s https://de8925wdxjkxu.cloudfront.net/api/v1/stats
# 2. security headers are present on the document
curl -sI https://de8925wdxjkxu.cloudfront.net/ | grep -Ei \
  'strict-transport-security|content-security-policy|x-content-type-options|referrer-policy'
# 3. /metrics is invisible without a token on the instance (404)
curl -s -o /dev/null -w '%{http_code}\n' https://de8925wdxjkxu.cloudfront.net/metrics
# 4. the origin port is closed from outside (must time out / refuse)
curl --max-time 5 -sS "http://$(terraform output -raw server_public_ip):8080/healthz"
# 5. alarms exist and are OK/INSUFFICIENT_DATA, none ALARM
aws cloudwatch describe-alarms --profile arpan --region ap-south-1 \
  --query 'MetricAlarms[].{Name:AlarmName,State:StateValue}'
aws cloudwatch describe-alarms --profile arpan --region us-east-1 \
  --query 'MetricAlarms[?contains(AlarmName, `cloudfront`)].{Name:AlarmName,State:StateValue}'
```

If a stale document is still served without the new headers, invalidate:
`aws cloudfront create-invalidation --distribution-id E3L4JHOIY7D944 --paths "/*"`.

## Follow-ups found but out of scope

1. `scripts/loadtest.sh:162` reads `http://$ADDR/metrics` with `curl -fsS` and no
   token. Against a server with no token configured that is now a 404 and the
   script's `metric()` returns nothing (with `set -e`, `curl -f` fails). It needs
   `-H "Authorization: Bearer $BROWS_PRIV_ADMIN_TOKEN"`, or a local server started
   without a token plus a fallback for the 404.
2. Still open from audit debt #2: the admin token is set out of band (no SSM
   read in the systemd unit), the origin hop is HTTP, and the human CLI user
   still has broad permissions.
3. No log shipping: the log group receives nothing, so none of the alarms use
   logs. That is audit debt #5, not fixed here.
4. The security headers are on the default behaviour only; `/api/*` responses get
   none. Reusing the same policy there is a one-line change if wanted.
5. `/metrics` stays exempt from rate limiting, so 401s from a wrong token are not
   throttled. The token is high entropy and `/admin/reload` is rate limited, so
   this is not a new exposure.
6. Cosmetic: `terraform init` warns that the backend's `dynamodb_table` argument
   is deprecated in favour of `use_lockfile`; and running Terraform from Windows
   updates `.terraform.lock.hcl` with `windows_amd64` hashes (the repo lock keeps
   the `linux_amd64` ones - `terraform init` in WSL restores what it needs).
