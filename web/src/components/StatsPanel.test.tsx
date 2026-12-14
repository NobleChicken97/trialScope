import { render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { mockApi, statsResponse } from '../test/helpers'
import { StatsPanel } from './StatsPanel'

function setTheme(theme: 'dark' | 'light'): () => void {
  const previous = document.documentElement.dataset.theme
  document.documentElement.dataset.theme = theme
  return () => {
    if (previous === undefined) {
      delete document.documentElement.dataset.theme
    } else {
      document.documentElement.dataset.theme = previous
    }
  }
}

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
    const { container } = render(<StatsPanel />)

    expect(await screen.findByText('2.5 ms')).toBeInTheDocument()
    expect(screen.getByText('12.0 ms')).toBeInTheDocument()
    expect(screen.getByText('40.0 ms')).toBeInTheDocument()
    expect(screen.getByText('100')).toBeInTheDocument()

    const chart = screen.getByRole('img', {
      name: /latency distribution over 100 requests/i,
    })
    expect(chart.children).toHaveLength(statsResponse.latency.buckets.length)
    expect(container.querySelector('.latency-bar--peak')).not.toBeNull()
    expect(container.querySelector('.latency-axis')).toHaveTextContent(
      '≤ 100 ms',
    )
  })

  it('renders aggregate demand and the long-query share', async () => {
    mockApi()
    render(<StatsPanel />)

    await screen.findByText('2.5 ms')
    const demand = screen.getByRole('region', { name: 'Search demand' })
    const figures = demand.querySelector('.demand-figures') as HTMLElement
    expect(within(demand).getByText('10.0%')).toBeInTheDocument()
    expect(within(figures).getByText('5')).toBeInTheDocument()
    expect(within(figures).getByText('2')).toBeInTheDocument()
    expect(within(figures).getByText('1 in 4')).toBeInTheDocument()
    expect(demand.querySelectorAll('.demand-bar')).toHaveLength(6)
  })

  it('repeats the histogram as a visible text summary', async () => {
    mockApi()
    const { container } = render(<StatsPanel />)

    await screen.findByText('2.5 ms')

    const caption = container.querySelector('.latency-caption')
    expect(caption).toHaveTextContent(/100 requests/)
    expect(caption).toHaveTextContent(/p50 2.5 ms/)
    expect(caption).toHaveTextContent(/p95 12.0 ms/)
    expect(caption).toHaveTextContent(/p99 40.0 ms/)
    expect(caption).toHaveTextContent(/at or under 5 ms: 40/)
    expect(caption).toHaveTextContent(/at or under 100 ms: 1\./)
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

  it('explains an unreachable API instead of echoing the fetch error', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockRejectedValue(new TypeError('Failed to fetch')),
    )
    render(<StatsPanel />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/could not be reached/i)
    expect(alert).not.toHaveTextContent(/Failed to fetch/)
    expect(alert).toHaveTextContent(/Check your connection/i)
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
  })

  it('reports a server failure with its status', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        json: async () => ({}),
        text: async () => '',
      } as unknown as Response),
    )
    render(<StatsPanel />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/HTTP 503/)
  })

  it.each(['dark', 'light'] as const)(
    'passes axe in the %s theme',
    async (theme) => {
      mockApi()
      const restoreTheme = setTheme(theme)
      try {
        const { container } = render(
          <main>
            <StatsPanel />
          </main>,
        )
        await screen.findByText('1,000')
        await expectNoA11yViolations(container)
      } finally {
        restoreTheme()
      }
    },
  )
})
