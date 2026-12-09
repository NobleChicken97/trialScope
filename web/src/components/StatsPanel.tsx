import { useEffect, useId, useState } from 'react'
import { getStats, isAbortError } from '../api'
import type { Latency, StatsResponse } from '../api'

/** Milliseconds with one decimal, matching the server's f64 values. */
function formatMs(value: number): string {
  return `${value.toFixed(1)} ms`
}

/**
 * Small technical bar histogram of the latency buckets.
 *
 * Buckets are cumulative `[upper bound, observations]`, so each bar shows the
 * observations that fall in its bucket (the difference from the previous
 * cumulative count). The drawing is one labelled image; its visible caption
 * repeats the same numbers as text, so the chart is readable without seeing
 * the bars. The tallest bucket is the one accent fill in the drawing.
 */
function LatencyHistogram({ latency }: { latency: Latency }) {
  const captionId = useId()
  const buckets = latency.buckets.map(([bound, cumulative], index) => ({
    bound,
    count: Math.max(
      0,
      cumulative - (index === 0 ? 0 : latency.buckets[index - 1][1]),
    ),
  }))
  const max = Math.max(...buckets.map((bucket) => bucket.count), 0)

  if (latency.count === 0) {
    return <p className="hint">No requests measured yet.</p>
  }
  if (max === 0) {
    return (
      <p className="hint">
        Every request took longer than the highest bucket
        {buckets.length > 0
          ? ` (${buckets[buckets.length - 1].bound} ms)`
          : ''}
        .
      </p>
    )
  }

  const peakIndex = buckets.reduce(
    (best, bucket, index) => (bucket.count > buckets[best].count ? index : best),
    0,
  )
  const summaryLabel = `Latency distribution over ${latency.count} requests: p50 ${formatMs(latency.p50_ms)}, p95 ${formatMs(latency.p95_ms)}, p99 ${formatMs(latency.p99_ms)}`
  const bucketSummary = buckets
    .map((bucket) => `at or under ${bucket.bound} ms: ${bucket.count}`)
    .join('; ')
  const lastBound = buckets[buckets.length - 1]?.bound

  return (
    <figure className="latency-figure">
      <div
        className="latency-histogram"
        role="img"
        aria-label={summaryLabel}
        aria-describedby={captionId}
      >
        {buckets.map((bucket, index) => (
          <div
            key={bucket.bound}
            className={
              index === peakIndex
                ? 'latency-bar latency-bar--peak'
                : 'latency-bar'
            }
            title={`≤ ${bucket.bound} ms: ${bucket.count} requests`}
          >
            <span
              className="latency-bar-fill"
              style={{ height: `${(bucket.count / max) * 100}%` }}
            />
          </div>
        ))}
      </div>
      <div className="latency-axis mono-label" aria-hidden="true">
        <span>0 ms</span>
        {lastBound !== undefined && <span>≤ {lastBound} ms</span>}
      </div>
      <figcaption className="latency-caption" id={captionId}>
        <span className="mono-label">Text summary</span>{' '}
        {latency.count.toLocaleString()} requests: p50{' '}
        {formatMs(latency.p50_ms)}, p95 {formatMs(latency.p95_ms)}, p99{' '}
        {formatMs(latency.p99_ms)}. Observations per bucket: {bucketSummary}.
      </figcaption>
    </figure>
  )
}

/** Index statistics from GET /api/v1/stats. */
export function StatsPanel() {
  const [stats, setStats] = useState<StatsResponse | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [reloadKey, setReloadKey] = useState(0)

  useEffect(() => {
    const controller = new AbortController()
    setError(null)
    getStats(controller.signal)
      .then((next) => setStats(next))
      .catch((caught: unknown) => {
        if (isAbortError(caught)) return
        setError(
          caught instanceof Error ? caught.message : 'Could not load statistics',
        )
      })
    return () => controller.abort()
  }, [reloadKey])

  return (
    <section className="stats-panel" aria-labelledby="stats-heading">
      <div className="stats-panel__head">
        <p className="mono-label stats-panel__kicker">INDEX / CURRENT</p>
        <h2 id="stats-heading">Index statistics</h2>
      </div>

      {error && (
        <div role="alert" className="error">
          <p>{error}</p>
          <button type="button" onClick={() => setReloadKey((key) => key + 1)}>
            Retry
          </button>
        </div>
      )}

      {!stats && !error && <p role="status">Loading statistics…</p>}

      {stats && (
        <>
          <dl className="stats-strip">
            <div className="stats-strip__item">
              <dt>Trials indexed</dt>
              <dd>{stats.documents.toLocaleString()}</dd>
            </div>
            <div className="stats-strip__item">
              <dt>Dictionary terms</dt>
              <dd>{stats.terms.toLocaleString()}</dd>
            </div>
            <div className="stats-strip__item">
              <dt>Segments</dt>
              <dd>{stats.segments}</dd>
            </div>
            <div className="stats-strip__item">
              <dt>Index version</dt>
              <dd className="stats-strip__code">
                <code>{stats.index_version}</code>
              </dd>
            </div>
            <div className="stats-strip__item">
              <dt>Registry snapshot</dt>
              <dd className="stats-strip__date">{stats.snapshot_date}</dd>
            </div>
          </dl>

          {stats.latency && (
            <section className="latency" aria-labelledby="latency-heading">
              <div className="latency__head">
                <h3 id="latency-heading">Request latency</h3>
                <p className="mono-label latency__note">Bucket counts</p>
              </div>
              <dl className="latency-percentiles">
                <div>
                  <dt>p50</dt>
                  <dd>{formatMs(stats.latency.p50_ms)}</dd>
                </div>
                <div>
                  <dt>p95</dt>
                  <dd>{formatMs(stats.latency.p95_ms)}</dd>
                </div>
                <div>
                  <dt>p99</dt>
                  <dd>{formatMs(stats.latency.p99_ms)}</dd>
                </div>
                <div>
                  <dt>Requests</dt>
                  <dd>{stats.latency.count.toLocaleString()}</dd>
                </div>
              </dl>
              <LatencyHistogram latency={stats.latency} />
            </section>
          )}
        </>
      )}
    </section>
  )
}
