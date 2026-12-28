# Runbook: deploy

> **Hosting is paused (2026-12-28).** The AWS stack was taken down when the
> cloud credits expired and `trialscope.noblechicken.me` is offline; this
> runbook is kept for the next deployment target and must not be run now.
> Local testing and smoke: `docs/runbooks/local-testing.md` (`make local`,
> `make local-smoke`).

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

Build with an **empty** `VITE_API_BASE`. The empty value is deliberate: it
makes the bundle call same-origin `/api/...` URLs, which CloudFront routes to
the instance. The code default is `http://localhost:8080`, so a plain
`npm run build` ships a site that calls the viewer's own machine
(`web/src/api.ts`; `docs/research/AUDIT.md` section 2.9).

```sh
cd web
npm ci
VITE_API_BASE= npm run build
cd ..
BUCKET=$(terraform -chdir=infra/envs/staging output -raw site_bucket)
DIST_ID=$(terraform -chdir=infra/envs/staging output -raw distribution_id)
aws s3 sync web/dist "s3://$BUCKET/" --delete
aws cloudfront create-invalidation --distribution-id "$DIST_ID" --paths "/*"
```

## 3. Server and index

The instance has no public SSH. Open a session through SSM:

```sh
INSTANCE_ID=$(terraform -chdir=infra/envs/staging output -raw instance_id)
aws ssm start-session --target "$INSTANCE_ID"
```

The deployed helper performs the artifact sync and service restart. It is the
sequence CP12 used and is defined in `scripts/deploy_instance_setup.sh`:

```sh
# on the instance - sync artifacts and binary, then restart:
sudo browspriv-sync
```

which runs:

```sh
aws s3 sync s3://browspriv-<ACCOUNT_ID>-staging-artifacts/artifacts /srv/browspriv/data
aws s3 cp s3://browspriv-<ACCOUNT_ID>-staging-artifacts/bin/browspriv-server \
  /srv/browspriv/bin/browspriv-server
chmod +x /srv/browspriv/bin/browspriv-server
sudo systemctl restart browspriv.service
```

Confirm the version that is actually serving:

```sh
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS http://127.0.0.1:8080/api/v1/stats   # index_version must be the new one
```

### Index-only update without a restart (pointer-based unit)

The CP12 unit passes an explicit `--index .../indexes/v2`, so an index change
there is the sync-and-restart above. When the unit is started with
`--pointer /srv/browspriv/data/indexes/CURRENT` (the CP13 hot swap), publish the
new version, point the pointer at it, and reload - no restart and no dropped
requests:

```sh
aws s3 sync s3://browspriv-<ACCOUNT_ID>-staging-artifacts/artifacts /srv/browspriv/data
printf 'v3\n' | sudo tee /srv/browspriv/data/indexes/CURRENT
curl -fsS -X POST \
  -H "Authorization: Bearer $BROWS_PRIV_ADMIN_TOKEN" \
  http://127.0.0.1:8080/admin/reload
curl -fsS http://127.0.0.1:8080/api/v1/stats   # index_version must be v3
```

`scripts/refresh_and_swap.sh` automates this sequence with a health check
before and after the swap and restores the previous pointer if the reload
fails (`docs/logs/CP13.md`).

## 4. Smoke test

```sh
IP=$(terraform -chdir=infra/envs/staging output -raw server_public_ip)
curl -fsS "http://$IP:8080/healthz"
curl -fsS "http://$IP:8080/api/v1/stats"
curl -fsS "http://$IP:8080/api/v1/search?q=diabetes&k=3"
```

From the repository root, the public smoke also checks the deployed HTML,
static route titles, API 404 semantics, search `brief`, stats `query_shapes`
and `events`, and match/auth/error paths:

```sh
python scripts/public_smoke.py
# or: python scripts/public_smoke.py --base https://staging.example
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
