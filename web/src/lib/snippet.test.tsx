import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { renderSnippet } from './snippet'

describe('renderSnippet', () => {
  it('renders <mark> highlights as elements around the marked text', () => {
    const { container } = render(<div>{renderSnippet('a <mark>b</mark> c')}</div>)

    expect(container.querySelectorAll('mark')).toHaveLength(1)
    expect(container.querySelector('mark')).toHaveTextContent('b')
    expect(container.textContent).toBe('a b c')
  })

  it('neutralizes a </mark><script> injection: only text is produced', () => {
    const attack = '</mark><script>alert(1)</script><mark>allowed</mark>'
    const { container } = render(<div>{renderSnippet(attack)}</div>)

    expect(container.querySelector('script')).toBeNull()
    expect(container.querySelector('mark')).toHaveTextContent('allowed')
    // The injected script tag is literal text, never an element.
    expect(container.textContent).toBe('<script>alert(1)</script>allowed')
  })

  it('keeps other tags as literal text even inside a mark', () => {
    const attack = '<mark><img src=x onerror="alert(1)">x</mark>'
    const { container } = render(<div>{renderSnippet(attack)}</div>)

    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('mark')?.textContent).toBe(
      '<img src=x onerror="alert(1)">x',
    )
  })

  it('treats an injected opening tag as a highlight, never as markup', () => {
    const { container } = render(<div>{renderSnippet('before <mark>after')}</div>)

    expect(container.querySelector('mark')).toHaveTextContent('after')
    expect(container.textContent).toBe('before after')
  })

  it('survives unbalanced marks without dropping text', () => {
    const { container } = render(
      <div>{renderSnippet('a<mark>b<mark>c</mark>d')}</div>,
    )

    expect(container.textContent).toBe('abcd')
    expect(container.querySelectorAll('mark').length).toBeGreaterThan(0)
  })

  it('uses the key prefix so multiple snippets can share a tree', () => {
    const { container } = render(
      <div>
        {renderSnippet('<mark>one</mark>', 'first')}
        {renderSnippet('<mark>two</mark>', 'second')}
      </div>,
    )

    expect(container.querySelectorAll('mark')).toHaveLength(2)
  })
})
