import { useEffect, useRef, useState } from 'react'
import type { InputHTMLAttributes, KeyboardEvent } from 'react'
import { isAbortError, suggestTerms } from '../api'
import type { Suggestion } from '../api'
import {
  MAX_SUGGESTIONS,
  MIN_SUGGEST_CHARS,
  SUGGEST_DEBOUNCE_MS,
  completeToken,
  lastToken,
} from '../lib/suggest'

interface SuggestInputProps {
  /** Id of the input element; the label points at it. */
  id: string
  /** Current text of the input. */
  value: string
  /** Called with the new text on every edit and on a picked suggestion. */
  onChange: (value: string) => void
  /** Props forwarded to the underlying input (type, placeholder, ...). */
  inputProps?: Omit<
    InputHTMLAttributes<HTMLInputElement>,
    'id' | 'value' | 'onChange' | 'role'
  >
}

/**
 * Text input with prefix completions from GET /api/v1/suggest.
 *
 * The last whitespace- or comma-separated token is completed. The listbox
 * follows the ARIA combobox pattern: ArrowDown/ArrowUp move the active
 * option, Enter inserts it, Escape closes the list. Requests are debounced,
 * and a new edit aborts the previous one. The endpoint is an enhancement:
 * when it fails, the list stays hidden without any error noise.
 */
export function SuggestInput({
  id,
  value,
  onChange,
  inputProps,
}: SuggestInputProps) {
  const [suggestions, setSuggestions] = useState<Suggestion[]>([])
  const [open, setOpen] = useState(false)
  const [active, setActive] = useState(-1)
  // The popup belongs to a focused combobox: a restored or auto-filled query
  // must not leave a listbox open while focus is elsewhere.
  const [focused, setFocused] = useState(false)
  const listId = `${id}-suggestions`
  const expanded = open && focused
  /** Token just picked; suppresses the request the completed value would trigger. */
  const pickedToken = useRef<string | null>(null)
  const prefix = lastToken(value).text

  useEffect(() => {
    if (prefix.length < MIN_SUGGEST_CHARS) {
      setSuggestions([])
      setOpen(false)
      setActive(-1)
      return
    }
    if (pickedToken.current === prefix) {
      pickedToken.current = null
      return
    }
    const controller = new AbortController()
    const timer = window.setTimeout(async () => {
      try {
        const result = await suggestTerms(
          prefix,
          MAX_SUGGESTIONS,
          controller.signal,
        )
        if (controller.signal.aborted) return
        const next = result.suggestions.slice(0, MAX_SUGGESTIONS)
        setSuggestions(next)
        setOpen(next.length > 0)
        setActive(-1)
      } catch (caught) {
        if (controller.signal.aborted || isAbortError(caught)) return
        setSuggestions([])
        setOpen(false)
        setActive(-1)
      }
    }, SUGGEST_DEBOUNCE_MS)
    return () => {
      window.clearTimeout(timer)
      controller.abort()
    }
  }, [prefix])

  const optionId = (index: number) => `${id}-suggestion-${index}`

  function choose(index: number) {
    const suggestion = suggestions[index]
    if (!suggestion) return
    pickedToken.current = suggestion.term
    onChange(completeToken(value, suggestion.term))
    setOpen(false)
    setActive(-1)
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      if (suggestions.length === 0) return
      event.preventDefault()
      setOpen(true)
      setActive((current) => {
        if (event.key === 'ArrowDown') return (current + 1) % suggestions.length
        return current <= 0 ? suggestions.length - 1 : current - 1
      })
    } else if (event.key === 'Enter') {
      if (open && active >= 0) {
        event.preventDefault()
        choose(active)
      }
    } else if (event.key === 'Escape') {
      if (open) {
        event.preventDefault()
        setOpen(false)
        setActive(-1)
      }
    } else if (event.key === 'Tab') {
      setOpen(false)
      setActive(-1)
    }
  }

  return (
    <div className="suggest-field">
      <input
        {...inputProps}
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        role="combobox"
        aria-expanded={expanded}
        aria-controls={expanded ? listId : undefined}
        aria-owns={expanded ? listId : undefined}
        aria-autocomplete="list"
        aria-activedescendant={expanded && active >= 0 ? optionId(active) : undefined}
        autoComplete="off"
        onKeyDown={handleKeyDown}
        onFocus={() => setFocused(true)}
        onBlur={() => {
          setFocused(false)
          setOpen(false)
          setActive(-1)
        }}
      />
      {expanded && (
        <ul
          className="suggest-list"
          id={listId}
          role="listbox"
          aria-label="Suggestions"
        >
          {suggestions.map((suggestion, index) => (
            <li
              key={suggestion.term}
              id={optionId(index)}
              role="option"
              aria-selected={index === active}
              aria-label={`${suggestion.term}, ${suggestion.source}, ${suggestion.doc_freq} matching documents`}
              title={`${suggestion.doc_freq} matching documents in the index`}
              className={
                index === active
                  ? 'suggest-option suggest-option--active'
                  : 'suggest-option'
              }
              onMouseDown={(event) => event.preventDefault()}
              onMouseEnter={() => setActive(index)}
              onClick={() => choose(index)}
            >
              <span className="suggest-term">{suggestion.term}</span>
              <span className="suggest-source">{suggestion.source}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
