# Runbook: rollback

Owner checkpoint: CP13 (atomic index swap + rollback drill) - see
`docs/checkpoints.md`. Paths and unit names below are fixed at CP12; update
this page then if they change.

## 1. Index rollback (pointer flip)

The index is versioned directories plus a `current` pointer, swapped
atomically (PRD 7.4). On the instance:

```sh
INSTANCE_ID=$(terraform -chdir=infra/envs/prod output -raw instance_id)
aws ssm start-session --target "$INSTANCE_ID"

ls -l /srv/browspriv/indexes                # versioned dirs + current -> vN
sudo ln -sfn /srv/browspriv/indexes/v3 /srv/browspriv/indexes/current   # previous version
sudo systemctl restart browspriv-server
curl -fsS http://127.0.0.1:8080/api/v1/stats   # confirm index_version
```

Restarting is the safe flip: the server reads the pointer at startup.

## 2. Application rollback

Redeploy the previous image tag (tags are listed in ECR; record them at CP12):

```sh
aws ecr list-images --repository-name browspriv-server --region ap-south-1
# pull the previous tag on the instance, then:
sudo systemctl restart browspriv-server
```

## 3. Frontend rollback

Re-sync the previous `web/dist` artifact and invalidate the cache:

```sh
BUCKET=$(terraform -chdir=infra/envs/prod output -raw site_bucket)
DIST_ID=$(terraform -chdir=infra/envs/prod output -raw distribution_id)
aws s3 sync <previous-dist-dir> "s3://$BUCKET/" --delete
aws cloudfront create-invalidation --distribution-id "$DIST_ID" --paths "/*"
```

## 4. Infrastructure rollback

Revert the offending commit (never rewrite history or force push), then plan
and apply with approval:

```sh
git revert <sha>
cd infra/envs/prod
terraform plan -out rollback.tfplan
terraform apply rollback.tfplan
```

## 5. Verify

```sh
IP=$(terraform -chdir=infra/envs/prod output -raw server_public_ip)
curl -fsS "http://$IP:8080/healthz"
curl -fsS "http://$IP:8080/api/v1/stats"
curl -fsS "http://$IP:8080/api/v1/search?q=diabetes&k=3"
```

Log the incident and the version restored in the current checkpoint log.
