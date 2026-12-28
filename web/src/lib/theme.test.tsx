import { act, fireEvent, render, screen } from '@testing-library/react'
import { hydrateRoot } from 'react-dom/client'
import type { Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { THEME_STORAGE_KEY, useTheme } from './theme'

function ThemeProbe() {
  const [theme, chooseTheme] = useTheme()
  return (
    <button
      type="button"
      onClick={() => chooseTheme(theme === 'dark' ? 'light' : 'dark')}
    >
      {theme}
    </button>
  )
}

function ReadTheme() {
  const [theme] = useTheme()
  return <p>{theme}</p>
}

/** A mutable OS light-preference media query whose change listeners fire. */
function stubOsPreference(initialLight: boolean) {
  let light = initialLight
  let listener: (() => void) | null = null
  vi.stubGlobal('matchMedia', (query: string) => ({
    get matches() {
      return query === '(prefers-color-scheme: light)' && light
    },
    media: query,
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener(type: string, handler: () => void) {
      if (type === 'change' && query === '(prefers-color-scheme: light)') {
        listener = handler
      }
    },
    removeEventListener(type: string) {
      if (type === 'change' && query === '(prefers-color-scheme: light)') {
        listener = null
      }
    },
    dispatchEvent: () => false,
  }))
  return {
    setLight(next: boolean) {
      light = next
      listener?.()
    },
  }
}

let root: Root | null = null

beforeEach(() => {
  window.localStorage.clear()
  delete document.documentElement.dataset.theme
})

afterEach(async () => {
  await act(async () => {
    root?.unmount()
    root = null
  })
  window.localStorage.clear()
  delete document.documentElement.dataset.theme
  document.documentElement.style.colorScheme = ''
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('useTheme', () => {
  it('resolves the saved palette on a client render and applies it', () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, 'light')
    render(<ThemeProbe />)

    expect(screen.getByRole('button')).toHaveTextContent('light')
    expect(document.documentElement.dataset.theme).toBe('light')
  })

  it('follows a light OS preference when no choice is saved', () => {
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === '(prefers-color-scheme: light)',
      media: query,
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent: () => false,
    }))
    render(<ThemeProbe />)

    expect(screen.getByRole('button')).toHaveTextContent('light')
    expect(document.documentElement.dataset.theme).toBe('light')
  })

  it('hydrates the dark shell snapshot then adopts the saved light palette', async () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, 'light')
    document.documentElement.dataset.theme = 'light'
    const container = document.createElement('div')
    container.innerHTML = '<p>dark</p>'
    document.body.append(container)
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await act(async () => {
      root = hydrateRoot(container, <ReadTheme />)
    })

    // The hydration render matched the dark shell; the browser's light
    // palette then took over without logging a mismatch.
    expect(container.querySelector('p')?.textContent).toBe('light')
    expect(document.documentElement.dataset.theme).toBe('light')
    expect(errors).not.toHaveBeenCalled()
    container.remove()
  })

  it('follows an OS palette change when no choice is saved', () => {
    const os = stubOsPreference(false)
    render(<ReadTheme />)
    expect(screen.getByText('dark')).toBeInTheDocument()
    expect(document.documentElement.dataset.theme).toBe('dark')

    act(() => {
      os.setLight(true)
    })

    expect(screen.getByText('light')).toBeInTheDocument()
    expect(document.documentElement.dataset.theme).toBe('light')
  })

  it('keeps a saved choice when the OS palette changes', () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, 'dark')
    const os = stubOsPreference(false)
    render(<ReadTheme />)
    expect(screen.getByText('dark')).toBeInTheDocument()

    act(() => {
      os.setLight(true)
    })

    expect(screen.getByText('dark')).toBeInTheDocument()
    expect(document.documentElement.dataset.theme).toBe('dark')
  })

  it('toggles even when storage refuses the write', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
    render(<ThemeProbe />)
    const button = screen.getByRole('button')
    expect(button).toHaveTextContent('dark')

    fireEvent.click(button)

    expect(button).toHaveTextContent('light')
    expect(document.documentElement.dataset.theme).toBe('light')
  })
})
