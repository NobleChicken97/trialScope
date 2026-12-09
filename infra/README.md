# browsPriv infrastructure

Terraform skeleton for the free-tier design recorded in
`docs/adr/016-cloud-topology-and-cost-plan.md` and PRD section 15. Nothing is
deployed yet; CP12 owns the first deploy.

## Layout

```
infra/
  modules/
    storage/    S3 buckets: static site + published index artifacts (private, SSE,
                versioned artifacts with a 30-day noncurrent lifecycle)
    compute/    one t3.micro-class EC2 instance, VPC with IGW only (no NAT/ALB/EKS),
                security group (8080 in from the CloudFront origin prefix list,
                80/443 out), SSM-only IAM, no SSH
    cdn/        CloudFront + OAC for the static site, S3 bucket policy, security
                response headers (HSTS, nosniff, referrer policy, CSP)
    monitoring/ CloudWatch log group (7-day retention) + monthly budget alarm
    alarms/     status-check, CPU and CloudFront 5xx alarms + optional SNS topic
  envs/
    staging/    disposable stack, 5 USD budget
    prod/       persistent stack, 10 USD budget
```

Every environment tags resources with `{ Project = "browsPriv", Env = var.env }`
through the provider's `default_tags`, and uses region `ap-south-1`.

## Prerequisites

- Terraform >= 1.6 and the AWS CLI with a working profile (`arpan`).
- Approval before creating any AWS resource (docs/budget.md).
- Terraform is **not installed** in this development environment, so `fmt` and
  `validate` have not been run here; they run in CI (PRD 15.5).

## One-time state bootstrap (requires approval)

Remote state lives in S3 with DynamoDB locking. These two resources do not
exist yet and must be created once, with approval, before `terraform init`:

```sh
aws s3api create-bucket --bucket browspriv-tfstate-<ACCOUNT_ID> \
  --region ap-south-1 --create-bucket-configuration LocationConstraint=ap-south-1
aws s3api put-bucket-versioning --bucket browspriv-tfstate-<ACCOUNT_ID> \
  --versioning-configuration Status=Enabled
aws s3api put-bucket-encryption --bucket browspriv-tfstate-<ACCOUNT_ID> \
  --server-side-encryption-configuration \
  '{"Rules":[{"ApplyServerSideEncryptionByDefault":{"SSEAlgorithm":"AES256"}}]}'
aws dynamodb create-table --table-name browspriv-tfstate-lock \
  --attribute-definitions AttributeName=LockID,AttributeType=S \
  --key-schema AttributeName=LockID,KeyType=HASH \
  --billing-mode PAY_PER_REQUEST --region ap-south-1
```

Do not reuse the `trakplus-*` buckets: they belong to another project.

## Usage

```sh
cd infra/envs/staging
terraform init
terraform fmt -check -recursive ../..
terraform validate
terraform plan -out tfplan
# apply only after explicit approval
terraform apply tfplan
```

Teardown for staging (`terraform destroy`) is safe because its buckets use
`force_destroy = true`; prod keeps its buckets.

No secrets belong in Terraform: use `terraform.tfvars` (git-ignored) for
non-secret values and SSM Parameter Store for anything sensitive.
