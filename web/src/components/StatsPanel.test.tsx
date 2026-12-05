import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { mockApi } from '../test/helpers'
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
})
