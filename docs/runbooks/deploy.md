# Runbook: deploy

Owner checkpoint: CP12 (first deploy) - see `docs/checkpoints.md`.
Promotion to production: CP20. Topology: `docs/adr/016-cloud-topology-and-cost-plan.md`.

Preconditions:

- Explicit approval for any AWS write (`docs/budget.md` rule 3).
- AWS CLI profile `arpan`, region `ap-south-1`; Terraform >= 1.6.
- Remote-state bucket and lock table exist (`infra/README.md`).
- The web bundle and the server image are built (Docker, PRD 15.1).

## 1. Infrastructure (staging first)

```sh
cd infra/envs/staging
terraform init
terraform plan -out tfplan
terraform apply tfplan
```

## 2. Static frontend

```sh
cd web && npm ci && npm run build && cd ..
BUCKET=$(terraform -chdir=infra/envs/staging output -raw site_bucket)
DIST_ID=$(terraform -chdir=infra/envs/staging output -raw distribution_id)
aws s3 sync web/dist "s3://$BUCKET/" --delete
aws cloudfront create-invalidation --distribution-id "$DIST_ID" --paths "/*"
```

## 3. Server

```sh
INSTANCE_ID=$(terraform -chdir=infra/envs/staging output -raw instance_id)
aws ssm start-session --target "$INSTANCE_ID"
# on the instance (unit name and paths are fixed at CP12):
sudo systemctl status browspriv-server
sudo systemctl restart browspriv-server
curl -fsS http://127.0.0.1:8080/healthz
```

## 4. Smoke test

```sh
IP=$(terraform -chdir=infra/envs/staging output -raw server_public_ip)
curl -fsS "http://$IP:8080/healthz"
curl -fsS "http://$IP:8080/api/v1/stats"
curl -fsS "http://$IP:8080/api/v1/search?q=diabetes&k=3"
```

## 5. Promote to production

Only after a green staging smoke test, a green relevance gate and approval:

```sh
cd infra/envs/prod
terraform plan -out tfplan && terraform apply tfplan
```

Then repeat steps 2-4 against the prod outputs and publish the same index
version with `docs/runbooks/rebuild-index.md`.

If anything fails, stop and use `docs/runbooks/rollback.md`.
