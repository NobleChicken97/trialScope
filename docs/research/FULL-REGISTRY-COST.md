# Full-registry serving: cost estimate

Date: 2026-12-13. Court condition 2 from
[COURT-FULL-REGISTRY-2026-12-13.md](COURT-FULL-REGISTRY-2026-12-13.md): price
the deploy before proposing it again.

## What is deployed today

| Item | Value | Source |
|---|---|---|
| Instance | `t3.micro`, 2 vCPU, 1 GiB | `aws ec2 describe-instances`, 2026-12-13 |
| Disk | 10 GB gp3 | `aws ec2 describe-volumes`, 2026-12-13 |
| Demo corpus | 9,000 studies | live `/api/v1/stats` |
| Measured RSS at 9k | 102 MB | `docs/logs/CP23-registry-scale.md` |
| Monthly alarm | ~10 USD | `docs/benchmarks/summary.md` |

## Full registry requirement

The measured full-registry process idles at **2.06 GiB** (2.16 GiB after ten
queries, VmHWM 2.22 GiB) — `docs/logs/CP-SERVING.md`. A 1 GiB instance cannot
serve it. The minimum viable size is 4 GiB (`t3.medium`); 8 GiB
(`t3.large`) leaves safer headroom for the OS, page cache and prewarm.

## Prices

AWS Pricing API, `AmazonEC2`, `ap-south-1` (Asia Pacific / Mumbai), Linux,
shared tenancy, on-demand, 730 hours/month. Queried 2026-12-13. Prices exclude
taxes, data transfer, backups, CloudFront and any savings plan.

| Instance | Memory | Hourly | Monthly (730 h) | With 20 GB gp3* | vs ~10 USD alarm |
|---|---:|---:|---:|---:|---|
| `t3.micro` (today) | 1 GiB | $0.01120 | $8.18 | $9.78 (10 GB) | inside |
| `t3.medium` | 4 GiB | $0.04480 | $32.70 | $34.30 | **3.4x** |
| `t3.large` | 8 GiB | $0.08960 | $65.41 | $67.01 | **6.7x** |

\* gp3 is $0.08/GB-month in this region. The current 10 GB volume is
$0.80/month; 20 GB is $1.60/month. The full store plus index is ~2 GB, so 10 GB
may be tight with the OS and logs; 20 GB is the safer estimate.

## Middle option

A 100,000-study demo needs ~469 MB RSS (`docs/logs/CP23-registry-scale.md`).
It does not require the full-registry 2 GB, but a 1 GiB `t3.micro` is still
tight with the OS; a 2 GiB `t3.small` is the natural step. Its on-demand price
is not in the table above because the court case is about the full registry;
query the Pricing API before choosing it. A 100k demo would be a coverage
increase without the full-registry run rate.

## Decision

- The full registry raises the monthly run rate from ~$9.78 to ~$34.30
  (`t3.medium`) or ~$67.01 (`t3.large`) — **3.4x to 6.7x** — and breaks the
  ~10 USD alarm by a wide margin.
- It is not justified until query-shape measurement or user evidence shows the
  coverage is worth the fixed cost.
- If coverage becomes the priority, a 100k demo on `t3.small` is the cheaper
  intermediate step to validate demand before paying for 615k.
- This is an estimate, not a bill. Re-query the Pricing API and re-check the
  instance/disk before any deploy.
