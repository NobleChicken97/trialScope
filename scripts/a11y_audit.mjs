#!/usr/bin/env node
/**
 * Deep accessibility audit for TrialScope.
 *
 * Measures what browser_qa.mjs cannot: real composited contrast ratios,
 * keyboard focus behavior under real CDP key events, motion gating and the
 * 320px layout. Read-only: it reports, it does not assert a pass/fail for
 * every finding (the contract tests in web/src/styles are the regression gate).
 *
 * Usage:
 *   node scripts/a11y_audit.mjs --dist web/dist [--json out.json]
 */
import { spawn } from 'node:child_process'
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, extname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const args = process.argv.slice(2)
const arg = (name, fallback) => {
  const i = args.indexOf(name)
  return i === -1 ? fallback : args[i + 1]
}

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.woff2': 'font/woff2',
}
const staticRoutes = JSON.parse(readFileSync(join(root, 'web', 'src', 'lib', 'staticRoutes.json'), 'utf8'))
const shells = new Set(
  (Array.isArray(staticRoutes) ? staticRoutes : staticRoutes.routes ?? Object.values(staticRoutes)).map(
    (r) => (typeof r === 'string' ? r : r.path ?? r.route),
  ),
)

function serveDist(distDir) {
  const dist = resolve(root, distDir)
  if (!existsSync(join(dist, 'index.html'))) throw new Error(`${dist} has no index.html`)
  const apiOrigin = arg('--api', 'https://trialscope.noblechicken.me').replace(/\/+$/, '')
  const resolveFile = (urlPath) => {
    const clean = decodeURIComponent(urlPath.split('?')[0])
    const direct = join(dist, clean)
    if (clean !== '/' && existsSync(direct) && statSync(direct).isFile()) return direct
    const shell = join(dist, clean.replace(/\/+$/, ''), 'index.html')
    if (clean !== '/' && shells.has(clean.replace(/\/+$/, '')) && existsSync(shell)) return shell
    return join(dist, 'index.html')
  }
  return new Promise((res) => {
    const server = createServer(async (req, resp) => {
      const url = req.url ?? '/'
      if (url.startsWith('/api/')) {
        try {
          const chunks = []
          for await (const chunk of req) chunks.push(chunk)
          const upstream = await fetch(apiOrigin + url, {
            method: req.method,
            headers: {
              accept: req.headers.accept ?? 'application/json',
              'content-type': req.headers['content-type'] ?? 'application/json',
            },
            body: ['GET', 'HEAD'].includes(req.method ?? 'GET') ? undefined : Buffer.concat(chunks),
          })
          const body = Buffer.from(await upstream.arrayBuffer())
          resp.writeHead(upstream.status, {
            'content-type': upstream.headers.get('content-type') ?? 'application/json',
            'cache-control': 'no-store',
          })
          resp.end(body)
        } catch (error) {
          resp.writeHead(502, { 'content-type': 'application/json' })
          resp.end(JSON.stringify({ error: String(error) }))
        }
        return
      }
      const file = resolveFile(url)
      resp.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' })
      createReadStream(file).pipe(resp)
    })
    server.listen(0, '127.0.0.1', () => res({ server, origin: `http://127.0.0.1:${server.address().port}` }))
  })
}

const local = await serveDist(arg('--dist', 'web/dist'))
const chromePath =
  process.env.CHROME_PATH ||
  ['C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe'].find(existsSync)
if (!chromePath) throw new Error('no Chrome found')

const profile = mkdtempSync(join(tmpdir(), 'trialscope-a11y-'))
const port = 9600 + Math.floor(Math.random() * 60)
const chrome = spawn(chromePath, [
  '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
  '--hide-scrollbars', `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, 'about:blank',
], { stdio: 'ignore' })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
for (let i = 0; i < 80; i += 1) {
  try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break } catch {}
  await sleep(150)
}
const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json()
const ws = new WebSocket(target.webSocketDebuggerUrl)
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j })
let nextId = 0
const pending = new Map()
ws.onmessage = (event) => {
  const msg = JSON.parse(event.data)
  if (msg.id) {
    const settle = pending.get(msg.id)
    pending.delete(msg.id)
    settle?.(msg)
  }
}
function send(method, params = {}) {
  return new Promise((res, rej) => {
    const id = ++nextId
    pending.set(id, (m) => (m.error ? rej(new Error(`${method}: ${JSON.stringify(m.error)}`)) : res(m.result)))
    ws.send(JSON.stringify({ id, method, params }))
  })
}
const evaluate = async (expression, awaitPromise = false) =>
  (await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise })).result.value

await send('Page.enable')
await send('Runtime.enable')

async function navigate(path, { width = 1280, height = 1000, theme = 'dark', motion = 'reduce', wait = 1800 } = {}) {
  await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 600 })
  await send('Emulation.setEmulatedMedia', {
    features: [
      { name: 'prefers-color-scheme', value: theme },
      { name: 'prefers-reduced-motion', value: motion },
    ],
  })
  await send('Page.navigate', { url: local.origin + path })
  await sleep(wait)
}

async function key(k) {
  const table = { Tab: [9, 'Tab'], Escape: [27, 'Escape'], Enter: [13, 'Enter'], ' ': [32, 'Space'] }
  const [vk, code] = table[k] ?? [0, k]
  for (const type of ['keyDown', 'keyUp']) {
    await send('Input.dispatchKeyEvent', {
      type, key: k === ' ' ? ' ' : k, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk,
    })
  }
  await sleep(120)
}

async function clickAt(x, y) {
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y })
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 })
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 })
  await sleep(400)
}

async function centerOf(selector) {
  return evaluate(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height }; })()`)
}

/* ---------------------------------------------------------------- page side */
const PAGE_HELPERS = `
window.__a11y = (() => {
  const parse = (value) => {
    if (!value || value === 'transparent') return { r: 0, g: 0, b: 0, a: 0 }
    const m = value.match(/rgba?\\(([^)]+)\\)/)
    if (!m) return { r: 255, g: 255, b: 255, a: 1 }
    const parts = m[1].split(/[\\s,\\/]+/).filter(Boolean).map(Number)
    return { r: parts[0], g: parts[1], b: parts[2], a: parts.length > 3 ? parts[3] : 1 }
  }
  const hex = (value) => {
    const v = value.replace('#', '')
    const full = v.length === 3 ? v.split('').map((c) => c + c).join('') : v
    return { r: parseInt(full.slice(0, 2), 16), g: parseInt(full.slice(2, 4), 16), b: parseInt(full.slice(4, 6), 16), a: full.length >= 8 ? parseInt(full.slice(6, 8), 16) / 255 : 1 }
  }
  const over = (fg, bg) => ({
    r: fg.r * fg.a + bg.r * (1 - fg.a),
    g: fg.g * fg.a + bg.g * (1 - fg.a),
    b: fg.b * fg.a + bg.b * (1 - fg.a),
    a: 1,
  })
  const lum = (c) => {
    const ch = (v) => { const s = v / 255; return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4) }
    return 0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
  }
  const ratio = (a, b) => { const l1 = lum(a), l2 = lum(b); return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05) }
  const colorString = (c) => 'rgb(' + Math.round(c.r) + ', ' + Math.round(c.g) + ', ' + Math.round(c.b) + ')'
  const gradientColors = (image) => {
    if (!image || image === 'none') return []
    const out = []
    const re = /rgba?\\([^)]*\\)|#[0-9a-fA-F]{3,8}/g
    let m
    while ((m = re.exec(image))) out.push(m[0][0] === '#' ? hex(m[0]) : parse(m[0]))
    if (/transparent/.test(image)) out.push({ r: 0, g: 0, b: 0, a: 0 })
    return out
  }
  const dedupe = (list) => {
    const seen = new Set()
    return list.filter((c) => { const k = Math.round(c.r) + ',' + Math.round(c.g) + ',' + Math.round(c.b); if (seen.has(k)) return false; seen.add(k); return true })
  }
  const backgrounds = (el) => {
    const layers = []
    for (let n = el; n; n = n.parentElement) {
      const cs = getComputedStyle(n)
      layers.push({ color: parse(cs.backgroundColor), image: cs.backgroundImage })
      if (n === document.documentElement) break
    }
    layers.reverse()
    let cands = [{ r: 255, g: 255, b: 255, a: 1 }]
    let imageBg = false
    for (const layer of layers) {
      const next = []
      const stops = gradientColors(layer.image)
      if (/url\\(/.test(layer.image)) imageBg = true
      for (const c of cands) {
        const base = layer.color.a > 0 ? over(layer.color, c) : c
        if (stops.length === 0) next.push(base)
        else for (const stop of stops) next.push(stop.a > 0 ? over(stop, base) : base)
      }
      cands = dedupe(next).slice(0, 12)
    }
    return { cands, imageBg }
  }
  const opacityOf = (el) => {
    let o = 1
    for (let n = el; n; n = n.parentElement) o *= Number(getComputedStyle(n).opacity || 1)
    return o
  }
  const label = (el) => {
    const cls = typeof el.className === 'string' ? el.className.trim().split(/\\s+/).slice(0, 2).join('.') : ''
    return el.tagName.toLowerCase() + (cls ? '.' + cls : '')
  }
  const directText = (el) => {
    let out = ''
    for (const node of el.childNodes) if (node.nodeType === 3) out += node.nodeValue
    return out.replace(/\\s+/g, ' ').trim()
  }
  const isVisible = (el) => {
    const cs = getComputedStyle(el)
    if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) return false
    // checkVisibility() also understands a closed <details>'s ::details-content
    // (content-visibility: hidden): those boxes still have a rect but are not
    // rendered, so they are not a contrast finding.
    if (el.checkVisibility && !el.checkVisibility({ contentVisibilityAuto: true, opacityProperty: true, visibilityProperty: true })) return false
    const r = el.getBoundingClientRect()
    return r.width > 0 && r.height > 0
  }
  const worst = (textColor, opacity, bg) => {
    let best = null
    for (const b of bg.cands) {
      const fg = over({ ...textColor, a: textColor.a * opacity }, b)
      const value = ratio(fg, b)
      if (best === null || value < best.ratio) best = { ratio: value, fg, bg: b }
    }
    return best
  }
  const textFailures = (root = document) => {
    const out = []
    for (const el of root.querySelectorAll('body *')) {
      const text = directText(el)
      if (!text) continue
      if (!isVisible(el)) continue
      const cs = getComputedStyle(el)
      const size = parseFloat(cs.fontSize)
      const weight = Number(cs.fontWeight) || 400
      const large = size >= 24 || (size >= 18.66 && weight >= 700)
      const bg = backgrounds(el)
      const worstCase = worst(parse(cs.color), opacityOf(el), bg)
      if (!worstCase) continue
      const need = large ? 3 : 4.5
      if (worstCase.ratio + 0.005 < need) {
        let chain = []
        for (let n = el; n && chain.length < 5; n = n.parentElement) {
          chain.push((n.tagName || '').toLowerCase() + '.' + String(n.className || '').split(/\s+/)[0])
        }
        out.push({
          el: label(el), text: text.slice(0, 40), theme: document.documentElement.dataset.theme || 'auto',
          size, weight, large, ratio: Number(worstCase.ratio.toFixed(2)), need,
          fg: colorString(worstCase.fg), bg: colorString(worstCase.bg),
          rawColor: cs.color,
          imageBg: bg.imageBg, opacity: Number(opacityOf(el).toFixed(2)),
          disabled: Boolean(el.closest(':disabled')) || el.getAttribute('aria-disabled') === 'true',
          ariaHidden: Boolean(el.closest('[aria-hidden="true"]')),
          outer: el.outerHTML.slice(0, 220),
          docTheme: document.documentElement.dataset.theme || 'auto',
          detailsOpen: el.closest('details') ? el.closest('details').open : null,
          chain: chain.join('<'),
        })
      }
    }
    return out
  }
  const placeholderFailures = () => {
    const out = []
    for (const el of document.querySelectorAll('input, textarea')) {
      if (!isVisible(el)) continue
      const cs = getComputedStyle(el, '::placeholder')
      if (!cs || cs.content === 'none') continue
      const bg = backgrounds(el)
      const worstCase = worst(parse(cs.color), Number(cs.opacity || 1), bg)
      if (worstCase && worstCase.ratio < 4.5) {
        out.push({ el: label(el), theme: document.documentElement.dataset.theme || 'auto', ratio: Number(worstCase.ratio.toFixed(2)), fg: colorString(worstCase.fg), bg: colorString(worstCase.bg) })
      }
    }
    return out
  }
  const borderFailures = () => {
    const out = []
    const controls = document.querySelectorAll('input, select, textarea, button, summary, [role=button]')
    for (const el of controls) {
      if (!isVisible(el)) continue
      const cs = getComputedStyle(el)
      const widths = [cs.borderTopWidth, cs.borderRightWidth, cs.borderBottomWidth, cs.borderLeftWidth].map(parseFloat)
      if (Math.max(...widths) === 0) continue
      const color = parse(cs.borderTopColor)
      if (color.a === 0) continue
      const bg = backgrounds(el)
      // A filled control is identified by its fill; its own boundary is not
      // the only visual cue, so 1.4.11 does not require the border itself.
      const own = parse(cs.backgroundColor)
      const parentBg = backgrounds(el.parentElement || el)
      if (own.a > 0 && parentBg.cands.some((b) => ratio(over(own, b), b) >= 3)) continue
      const worstCase = worst(color, 1, bg)
      if (worstCase && worstCase.ratio < 3) {
        out.push({ el: label(el), theme: document.documentElement.dataset.theme || 'auto', ratio: Number(worstCase.ratio.toFixed(2)), fg: colorString(worstCase.fg), bg: colorString(worstCase.bg) })
      }
    }
    return out
  }
  const decorationFailures = () => {
    const out = []
    for (const el of document.querySelectorAll('.term-link, .criterion-mark, .term-chip')) {
      if (!isVisible(el)) continue
      const cs = getComputedStyle(el)
      const color = parse(cs.textDecorationColor)
      if (color.a === 0) continue
      const bg = backgrounds(el)
      const worstCase = worst(color, 1, bg)
      if (worstCase && worstCase.ratio < 3) {
        out.push({ el: label(el), theme: document.documentElement.dataset.theme || 'auto', ratio: Number(worstCase.ratio.toFixed(2)), fg: colorString(worstCase.fg), bg: colorString(worstCase.bg) })
      }
    }
    return out
  }
  const describeActive = () => {
    const el = document.activeElement
    if (!el || el === document.body) return { tag: 'BODY', cls: '', text: '', id: '' }
    const r = el.getBoundingClientRect()
    return {
      tag: el.tagName, cls: typeof el.className === 'string' ? el.className : '', id: el.id,
      text: (el.getAttribute('aria-label') || el.textContent || '').trim().slice(0, 50),
      x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height),
      tabindex: el.getAttribute('tabindex'),
    }
  }
  const focusStyle = () => {
    const el = document.activeElement
    if (!el || el === document.body) return null
    const cs = getComputedStyle(el)
    const bg = backgrounds(el.parentElement || el)
    const outline = { width: parseFloat(cs.outlineWidth), style: cs.outlineStyle, color: parse(cs.outlineColor), offset: parseFloat(cs.outlineOffset) }
    let contrast = null
    if (outline.width > 0 && outline.style !== 'none') {
      let best = null
      for (const b of bg.cands) { const v = ratio(outline.color.a === 1 ? outline.color : over(outline.color, b), b); if (!best || v < best) best = v }
      contrast = Number(best.toFixed(2))
    }
    const shadow = cs.boxShadow && cs.boxShadow !== 'none' ? cs.boxShadow : ''
    return {
      el: label(el), outlineWidth: outline.width, outlineStyle: outline.style,
      outlineColor: colorString(outline.color), outlineContrast: contrast,
      boxShadow: shadow, hasIndicator: (outline.width > 0 && outline.style !== 'none') || shadow !== '',
    }
  }
  const overflow = () => ({
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth,
    overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    offenders: [...document.querySelectorAll('body *')].filter((el) => {
      const r = el.getBoundingClientRect()
      return r.width > 0 && (r.right > document.documentElement.clientWidth + 1 || r.left < -1)
    }).slice(0, 8).map((el) => label(el) + ' ' + Math.round(el.getBoundingClientRect().left) + '..' + Math.round(el.getBoundingClientRect().right)),
  })
  return { textFailures, placeholderFailures, borderFailures, decorationFailures, describeActive, focusStyle, overflow, backgrounds, parse, ratio }
})()
`

await send('Page.addScriptToEvaluateOnNewDocument', { source: PAGE_HELPERS })
await evaluate(PAGE_HELPERS)

const results = { contrast: [], placeholders: [], borders: [], decoration: [], keyboard: {}, motion: [], width320: [], notes: [] }

function addContrast(rows, where) {
  for (const row of rows) results.contrast.push({ where, ...row })
}

try {
  /* 1. Contrast across routes, widths, themes. */
  for (const width of [1280, 390]) {
    for (const theme of ['dark', 'light']) {
      for (const path of ['/', '/about', '/info', '/match', '/glossary']) {
        await navigate(path, { width, height: width < 600 ? 844 : 1000, theme })
        await evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}; true`)
        await sleep(150)
        const list = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.textFailures())`))
        addContrast(list, `${path} ${width}/${theme}`)
        const ph = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.placeholderFailures())`))
        for (const row of ph) results.placeholders.push({ where: `${path} ${width}/${theme}`, ...row })
        const bd = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.borderFailures())`))
        for (const row of bd) results.borders.push({ where: `${path} ${width}/${theme}`, ...row })
        const dec = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.decorationFailures())`))
        for (const row of dec) results.decoration.push({ where: `${path} ${width}/${theme}`, ...row })
      }
    }
  }

  /* Trial sheet contrast (dark + light). */
  for (const theme of ['dark', 'light']) {
    await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme, wait: 2200 })
    await evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}; true`)
    const btn = await evaluate(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.includes('View trial brief')); if (!b) return null; b.focus(); b.click(); return true })()`)
    if (btn) {
      await sleep(2200)
      const list = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.textFailures())`))
      addContrast(list, `/search sheet 1280/${theme}`)
      // open a reference panel and measure again
      await evaluate(`document.querySelector('.eligibility-text .term-link')?.click()`)
      await sleep(600)
      const panelList = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.textFailures())`))
      addContrast(panelList, `/search sheet+panel 1280/${theme}`)
    }
  }

  /* 2. Keyboard. */
  await navigate('/', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  await key('Tab')
  results.keyboard.skipLink = JSON.parse(await evaluate(`JSON.stringify({
    active: window.__a11y.describeActive(),
    visible: (() => { const a = document.activeElement; if (!a) return false; const r = a.getBoundingClientRect(); return r.left >= 0 && r.top >= 0 && r.width > 0; })(),
    style: window.__a11y.focusStyle(),
  })`))
  await key('Enter')
  results.keyboard.skipLinkAfterEnter = await evaluate(`document.activeElement?.id || document.activeElement?.tagName`)

  // Route change focus: focus the About nav link with Tab, activate with Enter.
  await navigate('/', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  let seq = []
  for (let i = 0; i < 12; i += 1) {
    await key('Tab')
    const d = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.describeActive())`))
    seq.push(d)
    if (d.tag === 'A' && d.text === 'About') break
  }
  const onAboutLink = seq[seq.length - 1]
  await key('Enter')
  await sleep(700)
  results.keyboard.routeChange = {
    focusedBefore: onAboutLink.text,
    after: JSON.parse(await evaluate(`JSON.stringify(window.__a11y.describeActive())`)),
    h1: await evaluate(`document.querySelector('main h1')?.textContent?.trim() || ''`),
  }

  // Full tab order on / plus invisible stops and positive tabindex.
  await navigate('/', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference', wait: 2400 })
  results.keyboard.positiveTabindex = await evaluate(`document.querySelectorAll('[tabindex]:not([tabindex="0"]):not([tabindex="-1"])').length`)
  const stops = []
  for (let i = 0; i < 70; i += 1) {
    await key('Tab')
    const d = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.describeActive())`))
    const f = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.focusStyle())`))
    stops.push({ ...d, indicator: f?.hasIndicator, indicatorContrast: f?.outlineContrast })
  }
  results.keyboard.stops = stops
  results.keyboard.invisibleStops = stops.filter((s) => s.tag !== 'BODY' && (s.w === 0 || s.h === 0 || s.x + s.w < 0 || s.y + s.h < 0))
  results.keyboard.noIndicator = stops.filter((s) => s.tag !== 'BODY' && !s.indicator)
  results.keyboard.lowContrastRing = stops.filter((s) => s.indicatorContrast !== null && s.indicatorContrast < 3)
  results.keyboard.saw = {
    search: stops.some((s) => s.id === 'trial-search'),
    filter: stops.some((s) => /filter|refine/i.test(s.text + s.cls)),
    sort: stops.some((s) => /sort/i.test(s.text + s.cls)),
    card: stops.some((s) => /result|trial/i.test(s.cls) && /view/i.test(s.text)),
    pagination: stops.some((s) => /next|page|prev/i.test(s.text + s.cls)),
  }

  // Results page: the natural tab order must reach filters, sort, cards and
  // pagination. 110 stops covers the full rail on a populated result set.
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference', wait: 3000 })
  const resultStops = []
  for (let i = 0; i < 110; i += 1) {
    await key('Tab')
    const d = JSON.parse(await evaluate(`JSON.stringify({
      ...window.__a11y.describeActive(),
      inFilter: !!document.activeElement?.closest?.('.filter'),
      inResults: !!document.activeElement?.closest?.('.results'),
    })`))
    resultStops.push(d)
  }
  results.keyboard.resultsPage = {
    total: resultStops.length,
    filter: resultStops.some((s) => s.inFilter),
    sort: resultStops.some((s) => /sort/i.test(s.text + s.cls)),
    card: resultStops.some((s) => /result|trial/i.test(s.cls) && /view|open/i.test(s.text)),
    pagination: resultStops.some((s) => /next|page|prev/i.test(s.text + s.cls)),
    paginationInDom: await evaluate(`document.querySelectorAll('[class*=pag], [aria-label*=page i], [aria-label*=next i]').length`),
    sample: [...new Set(resultStops.map((s) => s.cls || s.tag))].slice(0, 25),
  }

  // Focus indicator at 390, both themes, on representative controls.
  results.keyboard.mobileIndicators = []
  for (const theme of ['dark', 'light']) {
    await navigate('/', { width: 390, height: 844, theme, motion: 'no-preference' })
    for (let i = 0; i < 8; i += 1) {
      await key('Tab')
      const f = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.focusStyle())`))
      if (f) results.keyboard.mobileIndicators.push({ theme, ...f })
    }
  }

  // Dialog: open, focus, trap, Escape, restore.
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference', wait: 2200 })
  const cardCentre = await evaluate(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.includes('View trial brief')); if (!b) return null; b.scrollIntoView({block:'center'}); const r = b.getBoundingClientRect(); return { x: r.x + r.width/2, y: r.y + r.height/2 }; })()`)
  if (cardCentre) {
    await clickAt(cardCentre.x, cardCentre.y)
    await sleep(2200)
    const open = JSON.parse(await evaluate(`JSON.stringify({ active: window.__a11y.describeActive(), dialog: !!document.querySelector('[role=dialog]') })`))
    let trap = []
    for (let i = 0; i < 60; i += 1) {
      await key('Tab')
      const d = JSON.parse(await evaluate(`JSON.stringify({ ...window.__a11y.describeActive(), inside: document.querySelector('[role=dialog]')?.contains(document.activeElement) ?? false })`))
      trap.push(d)
    }
    const trapOutside = trap.filter((s) => !s.inside)
    const outside = trap.filter((s) => s.tag === 'BODY' || (!s.cls.includes('trial') && !s.cls.includes('modal') && !s.cls.includes('term') && !s.cls.includes('reference') && !s.cls.includes('criteria') && !s.cls.includes('spec') && !s.cls.includes('link') && !s.cls.includes('button') && !s.cls.includes('summary')))
    await key('Escape')
    await sleep(500)
    const closed = JSON.parse(await evaluate(`JSON.stringify({ dialog: !!document.querySelector('[role=dialog]'), active: window.__a11y.describeActive() })`))
    results.keyboard.dialog = { open, trapUnique: [...new Set(trap.map((s) => s.cls || s.tag))].slice(0, 30), trapOutside, closed }

    // Reference panel layer.
    await clickAt(cardCentre.x, cardCentre.y)
    await sleep(2200)
    await evaluate(`document.querySelector('.eligibility-text .term-link')?.click()`)
    await sleep(600)
    const panelOpen = JSON.parse(await evaluate(`JSON.stringify({ active: window.__a11y.describeActive(), panel: !!document.querySelector('#reference-panel') })`))
    await key('Escape')
    await sleep(400)
    const panelClosed = JSON.parse(await evaluate(`JSON.stringify({ active: window.__a11y.describeActive(), panel: !!document.querySelector('#reference-panel'), dialog: !!document.querySelector('[role=dialog]') })`))
    results.keyboard.reference = { panelOpen, panelClosed }
  }

  /* 3. Motion: computed under reduce and no-preference. */
  await navigate('/', { width: 1280, height: 1000, theme: 'dark', motion: 'reduce', wait: 800 })
  const reduceMotion = JSON.parse(await evaluate(`JSON.stringify((() => {
    const probe = (sel, prop) => [...document.querySelectorAll(sel)].slice(0, 3).map((el) => getComputedStyle(el)[prop]);
    return {
      heroAnimation: getComputedStyle(document.documentElement).animationName,
      buttonTransition: probe('button', 'transitionDuration').slice(0, 2),
      bodyAnimation: getComputedStyle(document.body).animationName,
      scrollBehavior: getComputedStyle(document.documentElement).scrollBehavior,
      revealTransition: probe('[data-reveal]', 'transitionDuration').slice(0, 2),
    };
  })())`))
  await navigate('/', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference', wait: 800 })
  const normalMotion = JSON.parse(await evaluate(`JSON.stringify((() => ({
    heroAnimation: getComputedStyle(document.querySelector('.hero') || document.body).animationName,
    buttonTransition: [...document.querySelectorAll('button')].slice(0, 2).map((el) => getComputedStyle(el).transitionDuration),
    revealTransition: [...document.querySelectorAll('[data-reveal]')].slice(0, 2).map((el) => getComputedStyle(el).transitionDuration),
    scrollBehavior: getComputedStyle(document.documentElement).scrollBehavior,
  }))())`))
  results.motion = { reduceMotion, normalMotion }

  /* 4. 320px. */
  for (const theme of ['dark', 'light']) {
    for (const path of ['/', '/match', '/about', '/info', '/glossary']) {
      await navigate(path, { width: 320, height: 640, theme, wait: 1800 })
      const ov = JSON.parse(await evaluate(`JSON.stringify(window.__a11y.overflow())`))
      const nav = JSON.parse(await evaluate(`JSON.stringify([...document.querySelectorAll('.site-nav a, .site-header a')].map((a) => { const r = a.getBoundingClientRect(); return { text: a.textContent.trim(), left: Math.round(r.left), right: Math.round(r.right), top: Math.round(r.top), h: Math.round(r.height) } }))`))
      results.width320.push({ where: `${path} 320/${theme}`, ...ov, nav })
    }
  }
  // Trial sheet at 320.
  await navigate('/search#q=diabetes', { width: 320, height: 640, theme: 'dark', wait: 3000 })
  const c320 = await evaluate(`(() => { const b = [...document.querySelectorAll('button')].find((x) => x.textContent.includes('View trial brief')); if (!b) return null; b.scrollIntoView({block:'center'}); const r = b.getBoundingClientRect(); return { x: r.x + r.width/2, y: r.y + r.height/2 }; })()`)
  if (c320) {
    await clickAt(c320.x, c320.y)
    await sleep(3000)
    results.width320.push({
      where: '/search sheet 320/dark',
      ...JSON.parse(await evaluate(`JSON.stringify(window.__a11y.overflow())`)),
      sheet: await evaluate(`(() => { const s = document.querySelector('.trial-sheet'); if (!s) return null; const r = s.getBoundingClientRect(); return { left: Math.round(r.left), right: Math.round(r.right), width: Math.round(r.width), scrollWidth: s.scrollWidth, clientWidth: s.clientWidth }; })()`),
    })
  }

  /* Named spot checks the brief calls out explicitly. */
  await navigate('/info', { width: 1280, height: 1000, theme: 'light', wait: 1200 })
  results.notes.push({
    where: '/info light stat values',
    values: JSON.parse(await evaluate(`JSON.stringify([...document.querySelectorAll('.stat-strip__value, .stat-band__value, .stats-panel .value')].slice(0, 8).map((el) => {
      const cs = getComputedStyle(el); const bg = window.__a11y.backgrounds(el);
      const color = window.__a11y.parse(cs.color);
      let worst = null;
      for (const b of bg.cands) { const v = window.__a11y.ratio(color, b); if (!worst || v < worst) worst = v }
      return { cls: el.className, text: el.textContent.trim().slice(0, 16), size: parseFloat(cs.fontSize), weight: cs.fontWeight, color: cs.color, bg: bg.cands.map((c) => Math.round(c.r) + ',' + Math.round(c.g) + ',' + Math.round(c.b)).slice(-1)[0], ratio: Number(worst.toFixed(2)) }
    }))`)),
  })
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'light', wait: 2600 })
  results.notes.push({
    where: '/search light muted + labels',
    rows: JSON.parse(await evaluate(`JSON.stringify([...document.querySelectorAll('.hint, .mono-label, .result-card__excerpt, .term-link, .chip')].slice(0, 12).map((el) => {
      const cs = getComputedStyle(el); const bg = window.__a11y.backgrounds(el); const color = window.__a11y.parse(cs.color);
      let worst = null; for (const b of bg.cands) { const v = window.__a11y.ratio(color, b); if (!worst || v < worst) worst = v }
      return { cls: String(el.className).slice(0, 40), color: cs.color, ratio: Number(worst.toFixed(2)), size: parseFloat(cs.fontSize) }
    }))`)),
  })

  /* Output. */
  const dedupeRows = (rows, keys) => {
    const seen = new Set()
    return rows.filter((r) => {
      const k = keys.map((k) => r[k]).join('|')
      if (seen.has(k)) return false
      seen.add(k)
      return true
    })
  }
  const report = {
    contrast: dedupeRows(results.contrast, ['el', 'text', 'ratio', 'fg', 'bg', 'theme']),
    placeholders: dedupeRows(results.placeholders, ['el', 'ratio', 'fg', 'bg', 'theme']),
    borders: dedupeRows(results.borders, ['el', 'ratio', 'fg', 'bg', 'theme']),
    decoration: dedupeRows(results.decoration, ['el', 'ratio', 'fg', 'bg', 'theme']),
    keyboard: results.keyboard,
    motion: results.motion,
    width320: results.width320,
    notes: results.notes,
  }
  console.log(JSON.stringify(report, null, 1))
  if (arg('--json')) writeFileSync(arg('--json'), JSON.stringify(results, null, 1))
} finally {
  ws.close()
  chrome.kill()
  local.server.close()
  try { rmSync(profile, { recursive: true, force: true }) } catch {}
}
