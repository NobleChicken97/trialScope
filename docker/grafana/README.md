# Grafana in the local stack

Grafana runs as the `grafana` service in `docker/compose.yaml` on
<http://127.0.0.1:3001> with anonymous viewer access and the login form
disabled, because local development needs no credentials and this stack
stores no secrets.

The Prometheus data source and the TrialScope overview dashboard are
provisioned from this directory (mounted read-only by compose):

- `provisioning/datasources/datasource.yml` — data source `Prometheus`
  (uid `prometheus`, default) at `http://prometheus:9090`.
- `provisioning/dashboards/dashboard.yml` — file provider `browspriv`
  reading `/var/lib/grafana/dashboards`, `allowUiUpdates: false`.
- `dashboards/trialscope-overview.json` — the overview dashboard
  (uid `trialscope-overview`): availability SLO and burn, search/match
  latency, cache hit ratio, verdicts, rate limiting and RSS. The SLO
  definitions behind the panels are in `docs/SLO.md`.

Open it at <http://127.0.0.1:3001/d/trialscope-overview>.

To change the dashboard, edit the JSON in this repo and restart (or wait
for the provider's 10s reload of) the `grafana` service; UI edits are not
saved back because `allowUiUpdates` is false. To add a panel, add it to
that JSON using data source uid `prometheus` and metric or recording-rule
names from `crates/server/src/metrics.rs` / `docker/prometheus/rules.yml`.
