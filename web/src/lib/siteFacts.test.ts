/**
 * The corpus number must come from one place.
 *
 * `index.html`, the hero copy and the route metadata all quote the indexed-trial
 * count. These assertions fail the moment one of them starts carrying its own
 * literal, which is what lets a re-index leave a stale number on one surface.
 */
import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  INDEX_DOCUMENTS,
  INDEX_DOCUMENTS_LABEL,
  SNAPSHOT_DATE,
  SNAPSHOT_LABEL,
} from './siteFacts'
import {
  HERO_EYEBROW_PREFIX,
  HERO_LEDE,
  HERO_LINE_ONE,
  HERO_STATS,
} from './heroCopy'
import { ROUTE_META } from './meta'

describe('site facts', () => {
  it('formats the document count the way the copy writes it', () => {
    expect(INDEX_DOCUMENTS).toBeGreaterThan(0)
    expect(INDEX_DOCUMENTS_LABEL).toBe(INDEX_DOCUMENTS.toLocaleString('en-US'))
    expect(SNAPSHOT_LABEL).toBe(`SNAPSHOT ${SNAPSHOT_DATE}`)
  })

  it('feeds the hero copy', () => {
    expect(HERO_EYEBROW_PREFIX).toContain(INDEX_DOCUMENTS_LABEL)
    expect(HERO_LINE_ONE).toContain(INDEX_DOCUMENTS_LABEL)
    expect(HERO_LEDE).toContain(INDEX_DOCUMENTS_LABEL)
    expect(HERO_STATS[0].value).toBe(INDEX_DOCUMENTS_LABEL)
  })

  it('feeds the search route description', () => {
    expect(ROUTE_META.search.description).toContain(INDEX_DOCUMENTS_LABEL)
  })

  it('leaves no literal count in index.html', () => {
    const here = dirname(fileURLToPath(import.meta.url))
    const html = readFileSync(join(here, '../../index.html'), 'utf8')
    expect(html).not.toMatch(/\b9,000\b/)
    expect(html.match(/%INDEX_DOCUMENTS%/g)?.length ?? 0).toBeGreaterThan(0)
  })
})
