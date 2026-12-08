import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { mockApi, statsResponse } from '../test/helpers'
import { StatsPanel } from './StatsPanel'

describe('StatsPanel', () => {
  it('renders index statistics from the API', async () => {
    mockApi()
    render(<StatsPanel />)

    expect(await screen.findByText('1,000')).toBeInTheDocument()
    expect(screen.getByText('v1')).toBeInTheDocument()
    expect(screen.getByText('2026-11-01')).toBeInTheDocument()
    expect(screen.getByText('50,000')).toBeInTheDocument()
  })

  it('renders the latency percentiles and a bar per bucket', async () => {
    mockApi()
    render(<StatsPanel />)

    expect(await screen.findByText('2.5 ms')).toBeInTheDocument()
    expect(screen.getByText('12.0 ms')).toBeInTheDocument()
    expect(screen.getByText('40.0 ms')).toBeInTheDocument()
    expect(screen.getByText('100')).toBeInTheDocument()

    const chart = screen.getByRole('img', {
      name: /latency distribution over 100 requests/i,
    })
    expect(chart.children).toHaveLength(statsResponse.latency.buckets.length)
  })

  it('renders zeros without a histogram when nothing was measured', async () => {
    mockApi({
      stats: {
        ...statsResponse,
        latency: {
          p50_ms: 0,
          p95_ms: 0,
          p99_ms: 0,
          count: 0,
          buckets: [[5, 0]],
        },
      },
    })
    render(<StatsPanel />)

    expect(await screen.findByText('No requests measured yet.')).toBeInTheDocument()
    expect(screen.getAllByText('0.0 ms')).toHaveLength(3)
    expect(screen.queryByRole('img')).not.toBeInTheDocument()
  })
})
