# ADR 016: Cloud topology and cost plan

- Status: Proposed (2026-12-06) - Option A is the default pending the CP10
  memory measurement; first deploy is CP12.
- Related: PRD v1.1 sections 4.3 and 15.2-15.7, `docs/budget.md`,
  `docs/checkpoints.md` (CP10, CP12, CP26), `infra/README.md`,
  `docs/runbooks/deploy.md`.

## Context

- The account is on the credit-based free plan: 118.23 USD remaining as of
  2026-12-06, credits expiring **2027-01-13** (`docs/budget.md`) - earlier than
  the February date the PRD assumed. Any resource that must keep running after
  that date has to fit the always-free allowances or be paid for.
- The PRD (15.2) leaves two API designs open: Option A, one always-on small
  instance; Option B, Lambda with the index in an image or fetched to ephemeral
  storage. CP10 measures memory and records the choice in `docs/budget.md`.
- Measured memory so far: the warm server resident set was **121.6 MiB
  (~122 MB)** on the 9,000-study sample (`docs/logs/CP13.md`). That is well
  under the 1 GB of a t3.micro, but the sample is smaller than the full
  snapshot, so CP10 re-measures before this is treated as settled.
- Known cost traps to avoid: NAT gateways, load balancers, EKS, Fargate, idle
  public IPv4 addresses, large EBS volumes, cross-region transfer and
  unlimited CloudWatch logs (PRD 4.3).

## Decision

- **API: Option A by default.** One t3.micro-class instance (verify the
  eligible type in the console), Ubuntu 24.04, 10 GiB gp3 root volume, the
  index and store on local disk. No NAT gateway, no load balancer, no EKS, no
  Fargate: a single VPC with one public subnet and an internet gateway.
- **Access:** SSM Session Manager only. No key pair, no port 22, no public SSH.
  The instance role carries `AmazonSSMManagedInstanceCore` plus a scoped
  inline policy (read the artifacts bucket, write the one log group).
- **Static frontend:** S3 (private, SSE) + CloudFront with an Origin Access
  Control, `PriceClass_100`, the default CloudFront certificate. No Route 53
  zone or ACM certificate unless a custom domain is later judged worth the
  monthly cost.
- **Observability and guardrails:** one CloudWatch log group with 7-day
  retention, a monthly budget alarm (5 USD staging, 10 USD prod), and the
  account's existing zero-spend budget as the outer safety net.
- **Infrastructure as code:** Terraform modules `storage`, `compute`, `cdn`,
  `monitoring`; `staging` and `prod` environments; S3 remote state with a
  DynamoDB lock table; region ap-south-1; every resource tagged
  `{ Project = "browsPriv", Env = var.env }`.
- **After the credits expire:** either stay inside the always-free allowances,
  accept the small monthly cost of Option A (the exact figure is written in
  `docs/budget.md` at CP10), or switch to the static fallback below.

## Static fallback plan

If the live API becomes unaffordable, the memory measurement rules out Option
A and Lambda is not cheaper, the project ships a static demo instead: the
frontend is published with precomputed results for a fixed set of example
queries and profiles, plus a recorded 2-3 minute demo video, the full
benchmark pages and reproduction instructions. The project's value does not
depend on a server staying online (PRD 15.7).

## Consequences

- One instance is a single point of failure and cannot scale; acceptable for a
  demo, and the static fallback covers the worst case.
- No SSH means SSM (and the instance role) is on the critical path for
  operations; the 443 egress rule and the SSM agent must keep working.
- The index must fit memory plus page cache; if CP10 shows it does not, the
  fallback or Option B is chosen instead.
- Staging is disposable (`force_destroy = true`) and must be stopped or
  destroyed when idle to keep the credit burn low.
- Open point for CP12: how the static frontend reaches the API - a CloudFront
  second origin for `/api/*` or a build-time API base URL with CORS on the
  server. Until then the security group allows 8080 directly, and the
  `api_ingress_cidrs` variable can be narrowed to the CloudFront origin-facing
  prefix list.
