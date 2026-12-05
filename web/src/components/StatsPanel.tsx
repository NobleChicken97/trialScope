import { useEffect, useState } from 'react'
import { getStats, isAbortError } from '../api'
import type { StatsResponse } from '../api'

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
        setError(caught instanceof Error ? caught.message : 'Could not load statistics')
      })
    return () => controller.abort()
  }, [reloadKey])

  return (
    <section className="stats-panel" aria-labelledby="stats-heading">
      <h2 id="stats-heading">Index statistics</h2>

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
        <dl className="stats-grid">
          <div>
            <dt>Trials indexed</dt>
            <dd>{stats.documents.toLocaleString()}</dd>
          </div>
          <div>
            <dt>Index version</dt>
            <dd>
              <code>{stats.index_version}</code>
            </dd>
          </div>
          <div>
            <dt>Registry snapshot</dt>
            <dd>{stats.snapshot_date}</dd>
          </div>
          <div>
            <dt>Dictionary terms</dt>
            <dd>{stats.terms.toLocaleString()}</dd>
          </div>
          <div>
            <dt>Segments</dt>
            <dd>{stats.segments}</dd>
          </div>
        </dl>
      )}
    </section>
  )
}
