#!/bin/sh
# Render the scrape config with the admin token substituted, then start
# Prometheus.
#
# Prometheus does not expand environment variables in its configuration file,
# so the `${BROWS_PRIV_ADMIN_TOKEN}` placeholder in the mounted template
# (/etc/prometheus/prometheus.yml.template) is substituted here into the
# rendered config. The token is a loopback-only local-dev value supplied by
# docker/compose.yaml to both the server and this service; avoid `|` and `&`
# in a custom value (sed replacement metacharacters).
set -eu

: "${BROWS_PRIV_ADMIN_TOKEN:?BROWS_PRIV_ADMIN_TOKEN must be set for the local scrape}"

sed "s|\${BROWS_PRIV_ADMIN_TOKEN}|${BROWS_PRIV_ADMIN_TOKEN}|g" \
  /etc/prometheus/prometheus.yml.template > /etc/prometheus/prometheus.yml

exec /bin/prometheus \
  --config.file=/etc/prometheus/prometheus.yml \
  --web.console.libraries=/usr/share/prometheus/console_libraries \
  --web.console.templates=/usr/share/prometheus/consoles \
  "$@"
