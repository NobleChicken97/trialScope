# TrialScope SLOs (local stack, E3-lite)

Scope: the loopback-only `docker/compose.yaml` stack (Prometheus + Grafana,
no collector, no OTel). Recording rules live in
`docker/prometheus/rules.yml`; the provisioned dashboard is
`docker/grafana/dashboards/trialscope-overview.json`. This is a local
measurement contract, not a public uptime promise.

## SLO-1: API availability 99.9% over 7 days

Available = any non-5xx answer on an `/api/.*` route. Rate-limited (429)
responses are excluded from the denominator: they are a correct answer.

```promql
slo:search_availability:ratio_rate5m
slo:search_availability:ratio_rate1h
# 1 - (sum(rate(http_requests_total{route=~"/api/.*",status=~"5.."}[window]))
#      / sum(rate(http_requests_total{route=~"/api/.*",status!="429"}[window])))
slo:api_5xx:ratio_rate5m   # the error ratio itself
```

Error budget = 0.1% of `/api/.*` requests over 7 days (the Prometheus
retention). Burn rate = `(1 - slo:search_availability:ratio_rate1h) / 0.001`;
1.0 burns the 7-day budget in 7 days at the current 1h rate.

**Policy (not enforced):** at a sustained burn >= 2, freeze non-urgent
serving changes until availability recovers. Nothing in the stack enforces
this; it is a stated rule for a human reading the dashboard.

## SLO-2: search latency

Targets from [latency-targets.md](benchmarks/latency-targets.md): short
queries p95 <= 40 ms; long natural-language queries p95 <= 150 ms interim
(40 ms stretch, unmet). The exported histogram
(`http_request_duration_seconds{route}`, no status or class label) cannot
split query classes yet, so the local signal is:

```promql
route:http_request_duration_seconds:p50:5m   # and :p95:5m, :p99:5m, by route
slo:search_latency_le40ms:ratio_rate1h       # share of search in le="0.04"
slo:search_latency_le40ms:ratio_rate7d       # same, needs full 7d retention
```

Treat search p95 as a smoke signal against the 150 ms ceiling, not as
proof of either per-class target.

## Not covered

- Per query-class latency split: needs a query-shape export (follow-up).
- Tracing / OTel collector: deferred (E3-lite is scrape-only).
- The deployed instance: no Prometheus there; see
  [prometheus.yml](../docker/prometheus.yml) header.

## Check it locally

```sh
docker compose -f docker/compose.yaml up --build
curl -fsS http://127.0.0.1:9090/api/v1/rules     # trialscope.rules evaluated
curl -fsS http://127.0.0.1:9090/api/v1/targets   # browspriv-server up
```

Grafana: <http://127.0.0.1:3001/d/trialscope-overview> (anonymous viewer,
no login; datasource `Prometheus`, uid `prometheus`, provisioned from
`docker/grafana/provisioning/`). Dashboard edits are made in the JSON in
this repo, not in the UI; `allowUiUpdates` is false.
