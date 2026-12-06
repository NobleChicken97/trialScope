# Grafana in the local stack

Grafana runs as the `grafana` service in `docker/compose.yaml` on
<http://127.0.0.1:3001> with anonymous viewer access and the login form
disabled, because local development needs no credentials and this stack stores
no secrets. Prometheus is pre-provisioned as a reachable data source candidate
(<http://127.0.0.1:9090>) but no dashboards are provisioned yet: the overview,
latency breakdown and release-history dashboards from PRD 15.6 are built during
the CP21 observability checkpoint, and the deployed instance keeps only a tiny
metrics footprint. To add one now, open the UI, add the Prometheus data source
with URL `http://prometheus:9090`, and save the dashboard as JSON under
`docker/grafana/` once provisioning is wired into the compose file.
