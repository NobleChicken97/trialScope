import { useState } from 'react'

interface CopyLinkButtonProps {
  /** Builds the link at click time, after flushing any pending URL write. */
  getLink: () => string
  /** One-line caution rendered next to the button. */
  warning?: string
}

/** Copies text, preferring the async clipboard and falling back to a textarea. */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    // No clipboard API, or permission denied: use the textarea fallback.
  }

  const area = document.createElement('textarea')
  area.value = text
  area.readOnly = true
  area.setAttribute('aria-hidden', 'true')
  area.style.position = 'fixed'
  area.style.top = '-1000px'
  document.body.appendChild(area)
  try {
    area.select()
    if (typeof document.execCommand !== 'function') return false
    return document.execCommand('copy')
  } catch {
    return false
  } finally {
    document.body.removeChild(area)
  }
}

/** "Copy link" button that reports the outcome politely. */
export function CopyLinkButton({ getLink, warning }: CopyLinkButtonProps) {
  const [message, setMessage] = useState('')

  async function handleCopy() {
    const copied = await copyText(getLink())
    setMessage(
      copied
        ? 'Link copied.'
        : 'Could not copy the link. Select the address bar and copy it manually.',
    )
  }

  return (
    <div className="copy-link">
      <button
        type="button"
        className="secondary-button"
        onClick={() => void handleCopy()}
      >
        Copy link
      </button>
      {warning !== undefined && <p className="hint copy-link-warning">{warning}</p>}
      <p className="hint copy-link-status" role="status" aria-live="polite">
        {message}
      </p>
    </div>
  )
}
