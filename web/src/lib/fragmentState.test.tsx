import { act, fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import { hydrateRoot } from 'react-dom/client'
import type { Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useMatchFragmentState, useSearchFragmentState } from './fragmentState'
import { matchStateToParams, searchStateToParams } from './urlstate'

function SearchProbe() {
  const fragment = useSearchFragmentState()
  return (
    <p data-testid="search">
      {`${fragment.client ? 'client' : 'server'}:${searchStateToParams(fragment.state).toString()}`}
    </p>
  )
}

function MatchProbe() {
  const fragment = useMatchFragmentState()
  return (
    <p data-testid="match">
      {`${fragment.client ? 'client' : 'server'}:${matchStateToParams(fragment.state).toString()}`}
    </p>
  )
}

function RerenderProbe() {
  const [count, setCount] = useState(0)
  useSearchFragmentState()
  return (
    <button type="button" onClick={() => setCount((value) => value + 1)}>
      {count}
    </button>
  )
}

let root: Root | null = null

beforeEach(() => {
  window.history.replaceState(null, '', '/')
})

afterEach(async () => {
  await act(async () => {
    root?.unmount()
    root = null
  })
  window.history.replaceState(null, '', '/')
  vi.restoreAllMocks()
})

describe('useSearchFragmentState', () => {
  it('reads search state from the current fragment on the client', () => {
    window.history.replaceState(null, '', '/search#q=diabetes&k=20')
    render(<SearchProbe />)

    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=diabetes&k=20',
    )
  })

  it('updates when a hashchange carries new search state', () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    render(<SearchProbe />)
    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=diabetes',
    )

    act(() => {
      window.history.replaceState(null, '', '/search#q=cancer&phase=PHASE3')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=cancer&phase=PHASE3',
    )
  })

  it('ignores an in-page anchor hash and keeps the page state', () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    render(<SearchProbe />)
    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=diabetes',
    )

    act(() => {
      window.history.replaceState(null, '', '/search#main')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    // The skip link and glossary anchors must not wipe the shared state.
    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=diabetes',
    )
  })

  it('clears the state on a hashchange to the bare route', () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    render(<SearchProbe />)
    expect(screen.getByTestId('search')).toHaveTextContent(
      'client:q=diabetes',
    )

    act(() => {
      window.history.replaceState(null, '', '/search')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    expect(screen.getByTestId('search')).toHaveTextContent('client:')
  })

  it('hydrates the empty server snapshot then adopts the fragment state', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const container = document.createElement('div')
    container.innerHTML = '<p data-testid="search">server:</p>'
    document.body.append(container)
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await act(async () => {
      root = hydrateRoot(container, <SearchProbe />)
    })

    expect(container.textContent).toBe('client:q=diabetes')
    expect(errors).not.toHaveBeenCalled()
    container.remove()
  })

  it('keeps the snapshot stable across unrelated rerenders', () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})
    render(<RerenderProbe />)
    const button = screen.getByRole('button')

    fireEvent.click(button)
    fireEvent.click(button)

    expect(button).toHaveTextContent('2')
    expect(errors).not.toHaveBeenCalled()
  })
})

describe('useMatchFragmentState', () => {
  it('reads and updates match state from the fragment', () => {
    window.history.replaceState(null, '', '/match')
    render(<MatchProbe />)
    expect(screen.getByTestId('match')).toHaveTextContent('client:')

    act(() => {
      window.history.replaceState(
        null,
        '',
        `/match#p=${encodeURIComponent(JSON.stringify({ a: 45, s: 'female' }))}`,
      )
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    expect(screen.getByTestId('match')).toHaveTextContent(
      'client:p=%7B%22a%22%3A45%2C%22s%22%3A%22female%22%7D',
    )
  })

  it('ignores an in-page anchor hash and keeps the match profile', () => {
    const hash = `#p=${encodeURIComponent(JSON.stringify({ a: 45 }))}`
    window.history.replaceState(null, '', `/match${hash}`)
    render(<MatchProbe />)
    expect(screen.getByTestId('match')).toHaveTextContent(
      'client:p=%7B%22a%22%3A45%7D',
    )

    act(() => {
      window.history.replaceState(null, '', '/match#main')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    expect(screen.getByTestId('match')).toHaveTextContent(
      'client:p=%7B%22a%22%3A45%7D',
    )
  })

  it('hydrates the empty server snapshot then adopts a match profile', async () => {
    const hash = `#p=${encodeURIComponent(JSON.stringify({ a: 45 }))}`
    window.history.replaceState(null, '', `/match${hash}`)
    const container = document.createElement('div')
    container.innerHTML = '<p data-testid="match">server:</p>'
    document.body.append(container)
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await act(async () => {
      root = hydrateRoot(container, <MatchProbe />)
    })

    expect(container.textContent).toBe('client:p=%7B%22a%22%3A45%7D')
    expect(errors).not.toHaveBeenCalled()
    container.remove()
  })
})
