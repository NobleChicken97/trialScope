# AWS budget and account facts

Recorded: 2026-12-06 (checkpoint 1). Re-verify in the console when anything looks stale.

## Account

- Account ID: <ACCOUNT_ID>
- CLI user: <CLI_USER> (created 2026-11-28), profile `arpan`, region ap-south-1 (Mumbai)
- Permissions: AdministratorAccess (account-wide). Treat every command as if it could
  destroy something: read before write, and create nothing without explicit approval.
- MFA: NOT enabled on the CLI user (checked 2026-12-06 with `iam list-mfa-devices`).
  ACTION FOR THE USER: enable MFA in the IAM console. It cannot be done from the CLI.

## Existing resources (do not touch)

- Budget "My Monthly Cost Budget": 10 USD/month (already exists - no new budget was created).
- S3 buckets `trakplus-backups` and `trakplus-tfstate-<ACCOUNT_ID>` belong to another
  project. Never read, write or delete them. Remote state for this project needs its
  own bucket (create only with approval).

## Free tier

- Account plan (from `aws freetier get-account-plan-state`, 2026-12-06): plan type FREE,
  status ACTIVE, remaining credits 118.23 USD, expiration 2027-01-13.
  This is EARLIER than the February date assumed in the PRD - re-check in the console
  and treat 2027-01-13 as the working deadline for credit-funded experiments.
- Always-free usages observed via `aws freetier get-free-tier-usage`: Glue catalog
  requests, CloudWatch alarms, and others (listing truncated at checkpoint 1).
- Decision checkpoint: CP10 (cost plan, section 15.7 of the PRD). Until then, no
  long-running AWS resources are created.

## Rules for this project

1. AWS CLI only - never the console through a browser skill.
2. Read-only calls before any write (`sts get-caller-identity`, `list*`, `describe*`).
3. No resource creation (EC2, Lambda, S3, CloudFront, ECR...) without explicit approval.
4. Least privilege for anything this project creates; never print or commit secrets.
5. CloudWatch log retention stays short; nothing is left running unattended.
6. Monthly cost review at every checkpoint that touches AWS.

## Open items

- [ ] User: enable MFA (mandatory).
- [ ] User: confirm free-tier plan type and end date from the console.
- [ ] Zero-spend alarm: needs an email/SNS endpoint from the user; the existing
      $10 budget is the current safety net.
- CP12: deployment topology decided and applied (Option A, staging) - see docs/logs/CP12.md.
