#!/bin/bash
# One-shot setup for the browsPriv API instance (staging), run via SSM.
# The first-boot user_data failed at `apt-get install awscli` (no candidate in
# this AMI), so this script installs the CLI via snap, writes the service unit
# and the artifact-sync helper, then syncs and starts the server.
# It is idempotent: rerun it any time the instance needs repair.
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive

if ! command -v aws >/dev/null 2>&1; then
  snap install aws-cli --classic
fi

install -d -m 0755 /srv/browspriv/bin /srv/browspriv/data /srv/browspriv/logs

cat > /usr/local/bin/browspriv-sync <<'SYNC'
#!/bin/bash
set -euo pipefail
aws s3 sync s3://browspriv-522412052856-staging-artifacts/artifacts /srv/browspriv/data
aws s3 cp s3://browspriv-522412052856-staging-artifacts/bin/browspriv-server /srv/browspriv/bin/browspriv-server
chmod +x /srv/browspriv/bin/browspriv-server
systemctl restart browspriv.service
SYNC
chmod +x /usr/local/bin/browspriv-sync

cat > /etc/systemd/system/browspriv.service <<'UNIT'
[Unit]
Description=browsPriv API server
After=network-online.target
Wants=network-online.target

[Service]
ExecStartPre=/bin/sh -c 'test -x /srv/browspriv/bin/browspriv-server'
ExecStart=/srv/browspriv/bin/browspriv-server --index /srv/browspriv/data/indexes/v2 --store /srv/browspriv/data/parsed/v1 --rules /srv/browspriv/data/eligibility/v1 --addr 0.0.0.0:8080
Restart=always
RestartSec=10

[Install]
WantedBy=multi-user.target
UNIT

systemctl daemon-reload
systemctl enable browspriv.service

/usr/local/bin/browspriv-sync
sleep 3
systemctl is-active browspriv
curl -s http://localhost:8080/healthz
echo
curl -s http://localhost:8080/api/v1/stats
