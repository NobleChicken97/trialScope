# Runbook: rotate secrets

Owner checkpoint: CP21 (hardening; runbooks are listed in PRD 15.6).
The server has no secrets today. When one is added (API token, admin key,
TLS key), it lives in SSM Parameter Store as a `SecureString` - never in git,
compose, Terraform or the image - and is rotated with this page.

## 1. Write the new value without leaking it

```sh
umask 077
cat > /tmp/browspriv-param.json <<'JSON'
{"Name":"/browspriv/prod/<name>","Type":"SecureString","Value":"REPLACE_WITH_NEW_VALUE","Overwrite":true}
JSON
aws ssm put-parameter --cli-input-json file:///tmp/browspriv-param.json --region ap-south-1
shred -u /tmp/browspriv-param.json 2>/dev/null || rm -f /tmp/browspriv-param.json
```

`--cli-input-json` keeps the value out of shell history and the process list.
Never print the value, and never paste it into a checkpoint log.

## 2. Restart the service so it re-reads

```sh
INSTANCE_ID=$(terraform -chdir=infra/envs/prod output -raw instance_id)
aws ssm send-command --instance-ids "$INSTANCE_ID" \
  --document-name AWS-RunShellScript \
  --parameters commands=["systemctl restart browspriv-server"] \
  --region ap-south-1 --comment "secret rotation"
```

## 3. Revoke the old credential at the source

Rotation is not done until the old value is invalidated where it was issued
(token issuer, certificate, upstream API). Then verify:

```sh
IP=$(terraform -chdir=infra/envs/prod output -raw server_public_ip)
curl -fsS "http://$IP:8080/healthz"
curl -fsS "http://$IP:8080/api/v1/stats"
```

## 4. If a secret leaked

Treat it as compromised: rotate immediately first, then clean history. Never
assume deleting a commit is enough.

## 5. Record

Note the parameter name, the rotation date and the reason in the current
checkpoint log. Do not record the value.
