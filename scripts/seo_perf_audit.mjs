#!/usr/bin/env node
/**
 * SEO, metadata, structured-data and load-timing audit for a TrialScope build.
 *
 * Separate from `browser_qa.mjs` on purpose: that script checks layout, a11y
 * and interaction; this one checks the layer a crawler and a first-time
 * visitor see - what is in `<head>` before and after JavaScript, whether the
 * sitemap and robots agree with the routes, whether the JSON-LD parses and
 * matches the page, and how long a cold load actually takes.
 *
 * Usage (Windows node, against a build in WSL):
 *   node scripts/seo_perf_audit.mjs --dist "\\wsl.localhost\Ubuntu\root\projects\trialscope\web\dist"
 *   node scripts/seo_perf_audit.mjs --dist web/dist --base https://trialscope.noblechicken.me
 *   node scripts/seo_perf_audit.mjs --dist web/dist --json audit.json
 *
 * `--dist` serves a build with the same routing rules as the CDN function
 * (nested route shells, SPA fallback for other paths) and gzip, so the byte
 * counts are comparable with production. `--base` audits a live origin
 * instead. No npm dependencies; requires Node 22+ and Chrome.
 */
import { spawn } from 'node:child_process'
import { createReadStream, existsSync, mkdtempSync, readFileSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, extname, join, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const here = dirname(fileURLToPath(import.meta.url))
const repoRoot = resolve(here, '..')
const argv = process.argv.slice(2)
const arg = (name, fallback) => {
  const index = argv.indexOf(name)
  return index === -1 ? fallback : argv[index + 1]
}
const has = (name) => argv.includes(name)

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.xml': 'application/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
}
const COMPRESSIBLE = new Set(['.js', '.css', '.html', '.json', '.xml', '.txt', '.svg', '.webmanifest'])

/** Routes the app renders, and the shell the site is supposed to serve for each. */
const ROUTES = ['/', '/match', '/about', '/info', '/glossary']
/** Routes that must have their own prerendered `index.html`. */
const SHELL_ROUTES = ['/match', '/about', '/info', '/glossary']

function readStaticRoutes() {
  const file = join(repoRoot, 'web', 'src', 'lib', 'staticRoutes.json')
  return JSON.parse(readFileSync(file, 'utf8'))
}

function serveDist(distDir, apiOrigin) {
  const dist = resolve(distDir)
  if (!existsSync(join(dist, 'index.html'))) {
    console.error(`seo_perf_audit: ${dist} has no index.html; run the build first`)
    process.exit(2)
  }
  const shells = new Set()
  for (const route of Object.values(readStaticRoutes())) {
    shells.add(String(route.path ?? '').replace(/\/+$/, ''))
  }
  const resolveFile = (urlPath) => {
    const clean = decodeURIComponent(urlPath.split('?')[0])
    const direct = join(dist, clean.split('/').join(sep))
    if (clean !== '/' && existsSync(direct) && statSync(direct).isFile()) return direct
    const trimmed = clean.replace(/\/+$/, '')
    const shell = join(dist, trimmed.split('/').join(sep), 'index.html')
    if (trimmed !== '' && shells.has(trimmed) && existsSync(shell)) return shell
    return join(dist, 'index.html')
  }
  return new Promise((ready) => {
    const server = createServer(async (request, response) => {
      const url = request.url ?? '/'
      if (url.startsWith('/api/')) {
        try {
          const chunks = []
          for await (const chunk of request) chunks.push(chunk)
          const upstream = await fetch(apiOrigin + url, {
            method: request.method,
            headers: {
              accept: request.headers.accept ?? 'application/json',
              'content-type': request.headers['content-type'] ?? 'application/json',
            },
            body: ['GET', 'HEAD'].includes(request.method ?? 'GET')
              ? undefined
              : Buffer.concat(chunks),
          })
          const body = Buffer.from(await upstream.arrayBuffer())
          response.writeHead(upstream.status, {
            'content-type': upstream.headers.get('content-type') ?? 'application/json',
            'cache-control': 'no-store',
          })
          response.end(body)
        } catch (error) {
          response.writeHead(502, { 'content-type': 'application/json' })
          response.end(JSON.stringify({ error: `proxy failed: ${String(error)}` }))
        }
        return
      }
      const file = resolveFile(url)
      const type = TYPES[extname(file)] ?? 'application/octet-stream'
      let body = readFileSync(file)
      const headers = { 'content-type': type, 'cache-control': 'no-store' }
      if (COMPRESSIBLE.has(extname(file)) && String(request.headers['accept-encoding'] ?? '').includes('gzip')) {
        body = gzipSync(body)
        headers['content-encoding'] = 'gzip'
      }
      response.writeHead(200, headers)
      response.end(body)
    })
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      console.log(`seo_perf_audit: serving ${dist} on http://127.0.0.1:${port} (api -> ${apiOrigin})`)
      ready({ server, origin: `http://127.0.0.1:${port}` })
    })
  })
}

const distArg = arg('--dist', '')
const local = distArg ? await serveDist(distArg, arg('--api', 'https://trialscope.noblechicken.me')) : null
const base = (arg('--base', local ? local.origin : 'https://trialscope.noblechicken.me')).replace(/\/+$/, '')
const jsonPath = arg('--json', '')
const only = (arg('--only', '') || '').split(',').filter(Boolean)

const chromePath =
  arg('--chrome', '') ||
  process.env.CHROME_PATH ||
  [
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
  ].find((candidate) => existsSync(candidate))
if (!chromePath) {
  console.error('seo_perf_audit: no Chrome found; pass --chrome or set CHROME_PATH')
  process.exit(2)
}

const profile = mkdtempSync(join(tmpdir(), 'trialscope-seo-'))
const port = 9810 + Math.floor(Math.random() * 60)
const chrome = spawn(
  chromePath,
  [
    '--headless=new',
    '--disable-gpu',
    '--no-first-run',
    '--no-default-browser-check',
    '--hide-scrollbars',
    `--user-data-dir=${profile}`,
    `--remote-debugging-port=${port}`,
    'about:blank',
  ],
  { stdio: 'ignore' },
)
const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
let ready = false
for (let i = 0; i < 80; i += 1) {
  try {
    const response = await fetch(`http://127.0.0.1:${port}/json/version`)
    if (response.ok) {
      ready = true
      break
    }
  } catch {
    /* still starting */
  }
  await sleep(150)
}
if (!ready) {
  chrome.kill()
  console.error('seo_perf_audit: Chrome debugging endpoint did not start')
  process.exit(2)
}
const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json()
const ws = new WebSocket(target.webSocketDebuggerUrl)
await new Promise((done, fail) => {
  ws.onopen = done
  ws.onerror = fail
})
let nextId = 0
const pending = new Map()
let events = []
ws.onmessage = (event) => {
  const message = JSON.parse(event.data)
  if (message.id) {
    const settle = pending.get(message.id)
    pending.delete(message.id)
    if (settle) settle(message)
  } else {
    events.push(message)
  }
}
function send(method, params = {}) {
  return new Promise((done, fail) => {
    const id = ++nextId
    pending.set(id, (message) => {
      if (message.error) fail(new Error(`${method}: ${JSON.stringify(message.error)}`))
      else done(message.result)
    })
    ws.send(JSON.stringify({ id, method, params }))
  })
}
const evaluate = async (expression, awaitPromise = false) => {
  const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise })
  if (result.exceptionDetails) throw new Error(`evaluate: ${result.exceptionDetails.text} ${expression.slice(0, 120)}`)
  return result.result.value
}

await send('Page.enable')
await send('Runtime.enable')
await send('Network.enable')
await send('Log.enable')

const failures = []
const results = { metadata: {}, perf: [], states: {}, sitemap: {}, jsonld: {}, static: {}, notes: [] }
const fail = (scope, message, detail = '') => {
  const line = `${scope}: ${message}${detail ? ` — ${detail}` : ''}`
  console.log(`FAIL ${line}`)
  failures.push(line)
}
const pass = (scope, message) => console.log(`ok   ${scope}: ${message}`)
const note = (message) => {
  console.log(`note ${message}`)
  results.notes.push(message)
}
const want = (scope, condition, message, detail = '') => {
  if (condition) pass(scope, message)
  else fail(scope, message, detail)
  return Boolean(condition)
}

/** Vitals collectors, installed before any page script runs. */
const VITALS_SOURCE = `
window.__vitals = { lcp: null, lcpElement: null, cls: 0, shifts: [] };
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      window.__vitals.lcp = entry.startTime;
      window.__vitals.lcpElement = entry.element
        ? entry.element.tagName + (entry.element.className ? '.' + String(entry.element.className).split(' ')[0] : '')
        : (entry.url || null);
    }
  }).observe({ type: 'largest-contentful-paint', buffered: true });
} catch {}
try {
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) {
      if (entry.hadRecentInput) continue;
      window.__vitals.cls += entry.value;
      window.__vitals.shifts.push({ value: entry.value, at: Math.round(entry.startTime) });
    }
  }).observe({ type: 'layout-shift', buffered: true });
} catch {}
`
await send('Page.addScriptToEvaluateOnNewDocument', { source: VITALS_SOURCE })

/** Navigates and waits for the load event, then for the app to settle. */
async function go(path, { width = 1280, height = 900, settle = 1200, scripts = true } = {}) {
  await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 600 })
  await send('Emulation.setScriptExecutionDisabled', { value: !scripts })
  events = []
  const loaded = new Promise((done) => {
    const started = Date.now()
    const timer = setInterval(() => {
      if (events.some((entry) => entry.method === 'Page.loadEventFired') || Date.now() - started > 15000) {
        clearInterval(timer)
        done()
      }
    }, 25)
  })
  await send('Page.navigate', { url: base + path })
  await loaded
  if (settle > 0) await sleep(settle)
}

/** Reads what a crawler or unfurler gets before JavaScript runs. */
async function staticHead(path) {
  const response = await fetch(base + path)
  const html = await response.text()
  return { status: response.status, html }
}

const count = (html, pattern) => (html.match(pattern) ?? []).length
const one = (html, pattern) => html.match(pattern)?.[1] ?? null

async function auditMetadata(path) {
  const { status, html } = await staticHead(path)
  const scope = `static ${path}`
  // Only the document head counts: prerendered bodies legitimately contain
  // inline SVG <title> elements, which are not the page title.
  const head = html.match(/<head[\s\S]*?<\/head>/i)?.[0] ?? html
  const row = {
    status,
    title: one(head, /<title>([^<]*)<\/title>/),
    titleCount: count(head, /<title>/g),
    description: one(html, /<meta\s+name="description"\s+content="([^"]*)"/),
    descriptionCount: count(html, /<meta\s+name="description"/g),
    canonical: one(html, /<link\s+rel="canonical"\s+href="([^"]*)"/),
    canonicalCount: count(html, /<link\s+rel="canonical"/g),
    ogTitle: one(html, /<meta\s+property="og:title"\s+content="([^"]*)"/),
    ogDescription: one(html, /<meta\s+property="og:description"\s+content="([^"]*)"/),
    ogUrl: one(html, /<meta\s+property="og:url"\s+content="([^"]*)"/),
    ogType: one(html, /<meta\s+property="og:type"\s+content="([^"]*)"/),
    ogImage: one(html, /<meta\s+property="og:image"\s+content="([^"]*)"/),
    twitterCard: one(html, /<meta\s+name="twitter:card"\s+content="([^"]*)"/),
    twitterTitle: one(html, /<meta\s+name="twitter:title"\s+content="([^"]*)"/),
    twitterDescription: one(html, /<meta\s+name="twitter:description"\s+content="([^"]*)"/),
    robots: one(html, /<meta\s+name="robots"\s+content="([^"]*)"/),
    themeColorCount: count(html, /<meta\s+name="theme-color"/g),
    viewport: one(html, /<meta\s+name="viewport"\s+content="([^"]*)"/),
    htmlLang: one(html, /<html\s+lang="([^"]*)"/),
    jsonLdBlocks: count(html, /<script type="application\/ld\+json">/g),
    blockingScripts: [...html.matchAll(/<script(?![^>]*\b(?:type="module"|async|defer|application\/ld\+json))([^>]*)>/g)].map(
      (match) => match[1].trim(),
    ),
  }
  want(scope, status === 200, 'returns 200', String(status))
  want(scope, row.titleCount === 1, 'exactly one <title>', String(row.titleCount))
  want(scope, row.descriptionCount === 1, 'exactly one meta description', String(row.descriptionCount))
  want(scope, row.canonicalCount === 1, 'exactly one canonical', String(row.canonicalCount))
  want(scope, row.canonical === `https://trialscope.noblechicken.me${path === '/' ? '/' : path}`, `canonical points at ${path}`, String(row.canonical))
  want(scope, row.ogUrl === row.canonical, 'og:url equals canonical', `${row.ogUrl} vs ${row.canonical}`)
  want(scope, row.ogType === 'website', 'og:type is website', String(row.ogType))
  want(scope, Boolean(row.ogTitle), 'og:title present')
  want(scope, Boolean(row.ogDescription), 'og:description present')
  want(scope, row.twitterCard === 'summary_large_image', 'twitter:card is summary_large_image', String(row.twitterCard))
  want(scope, Boolean(row.twitterTitle), 'twitter:title present')
  want(scope, row.themeColorCount >= 1 && row.themeColorCount <= 2, 'theme-color is media-gated (1-2 tags)', String(row.themeColorCount))
  want(scope, /width=device-width/.test(row.viewport ?? ''), 'viewport is responsive', String(row.viewport))
  want(scope, row.htmlLang === 'en', 'html lang is en', String(row.htmlLang))
  want(scope, row.blockingScripts.length <= 1, 'at most one render-blocking script (theme.js)', JSON.stringify(row.blockingScripts))
  want(scope, row.jsonLdBlocks === 1, 'one JSON-LD block', String(row.jsonLdBlocks))
  results.static[path] = row
  return row
}

/** Reads the same fields from the live DOM after React has rendered. */
async function auditHydrated(path, route) {
  await go(path, { settle: 1400 })
  const state = JSON.parse(
    await evaluate(`JSON.stringify({
      title: document.title,
      titleTags: document.querySelectorAll('head title').length,
      descriptions: document.querySelectorAll('meta[name="description"]').length,
      canonicals: [...document.querySelectorAll('link[rel="canonical"]')].map((l) => l.getAttribute('href')),
      ogTitle: document.querySelector('meta[property="og:title"]')?.content ?? null,
      ogUrl: document.querySelector('meta[property="og:url"]')?.content ?? null,
      ogDescription: document.querySelector('meta[property="og:description"]')?.content ?? null,
      twTitle: document.querySelector('meta[name="twitter:title"]')?.content ?? null,
      twDescription: document.querySelector('meta[name="twitter:description"]')?.content ?? null,
      robots: document.querySelector('meta[name="robots"]')?.content ?? null,
      h1: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()),
      navCurrent: document.querySelector('.site-nav [aria-current="page"]')?.textContent?.trim() ?? null,
      rendered: (document.getElementById('root')?.childElementCount ?? 0) > 0,
    })`),
  )
  const scope = `hydrated ${path}`
  want(scope, state.titleTags === 1, 'one <title> after hydration', String(state.titleTags))
  want(scope, state.descriptions === 1, 'one meta description after hydration', String(state.descriptions))
  want(scope, state.canonicals.length === 1, 'one canonical after hydration', JSON.stringify(state.canonicals))
  want(scope, state.canonicals[0] === `https://trialscope.noblechicken.me${path === '/' ? '/' : path}`, 'canonical points at the route', String(state.canonicals[0]))
  want(scope, state.ogTitle === state.title, 'og:title tracks the document title', `${state.ogTitle} vs ${state.title}`)
  want(scope, state.ogUrl === state.canonicals[0], 'og:url tracks the canonical', `${state.ogUrl} vs ${state.canonicals[0]}`)
  want(scope, state.twTitle === state.title, 'twitter:title tracks the title')
  want(scope, state.h1.length === 1, 'exactly one h1', JSON.stringify(state.h1))
  want(scope, state.rendered, 'the app rendered into #root')
  results.metadata[route] = state
  return state
}

/** Cold-load timings on one route and viewport. */
async function measure(path, width, height, label) {
  await send('Network.setCacheDisabled', { cacheDisabled: true })
  await send('Network.clearBrowserCache')
  await go(path, { width, height, settle: 1800 })
  const timing = await evaluate(`(() => {
    const nav = performance.getEntriesByType('navigation')[0];
    const paints = {};
    for (const entry of performance.getEntriesByType('paint')) paints[entry.name] = entry.startTime;
    const resources = performance.getEntriesByType('resource').map((entry) => ({
      name: new URL(entry.name).pathname,
      type: entry.initiatorType,
      transfer: entry.transferSize,
      encoded: entry.encodedBodySize,
      decoded: entry.decodedBodySize,
      start: entry.startTime,
      duration: entry.duration,
    }));
    const kind = (name) => name.endsWith('.js') ? 'js'
      : name.endsWith('.css') ? 'css'
      : name.endsWith('.woff2') ? 'font'
      : name.endsWith('.html') || name === '/' ? 'html'
      : 'other';
    const bytes = {};
    for (const resource of resources) {
      const key = kind(resource.name);
      bytes[key] = bytes[key] ?? { transfer: 0, encoded: 0, decoded: 0, count: 0 };
      bytes[key].transfer += resource.transfer;
      bytes[key].encoded += resource.encoded;
      bytes[key].decoded += resource.decoded;
      bytes[key].count += 1;
    }
    return JSON.stringify({
      ttfb: nav.responseStart,
      dcl: nav.domContentLoadedEventEnd,
      load: nav.loadEventEnd,
      fp: paints['first-paint'] ?? null,
      fcp: paints['first-contentful-paint'] ?? null,
      lcp: window.__vitals.lcp,
      lcpElement: window.__vitals.lcpElement,
      cls: window.__vitals.cls,
      shifts: window.__vitals.shifts,
      bytes,
      resources: resources.map((r) => ({ name: r.name, type: kind(r.name), transfer: r.transfer, duration: r.duration })),
    });
  })()`)
  const parsed = JSON.parse(timing)
  const row = { label, path, width, ...parsed }
  results.perf.push(row)
  return row
}

function fmt(n) {
  if (n === null || n === undefined) return 'n/a'
  return Math.round(n * 10) / 10 + ''
}
function kb(n) {
  if (!n) return '0'
  return (n / 1024).toFixed(1)
}
function printPerf(rows, title) {
  console.log(`\n${title}`)
  console.log('route  w    TTFB  DCL   load   FP    FCP   LCP   CLS   JS(enc/dec)  CSS(enc/dec)  fonts(enc)  total')
  for (const row of rows) {
    const js = row.bytes.js ?? { encoded: 0, decoded: 0 }
    const css = row.bytes.css ?? { encoded: 0, decoded: 0 }
    const font = row.bytes.font ?? { encoded: 0 }
    const total = Object.values(row.bytes).reduce((sum, entry) => sum + entry.encoded, 0)
    console.log(
      [
        row.path.padEnd(6),
        String(row.width).padEnd(4),
        fmt(row.ttfb).padEnd(5),
        fmt(row.dcl).padEnd(5),
        fmt(row.load).padEnd(6),
        fmt(row.fp).padEnd(5),
        fmt(row.fcp).padEnd(5),
        fmt(row.lcp).padEnd(5),
        (Math.round(row.cls * 1000) / 1000).toString().padEnd(5),
        `${kb(js.encoded)}/${kb(js.decoded)}`.padEnd(12),
        `${kb(css.encoded)}/${kb(css.decoded)}`.padEnd(13),
        kb(font.encoded).padEnd(11),
        kb(total),
      ].join('  '),
    )
  }
  console.log('(ms; bytes in KiB; enc = compressed on the wire, dec = uncompressed)')
}

/* ------------------------------------------------------------------ sitemap */
function auditSitemap() {
  const publicDir = join(repoRoot, 'web', 'public')
  const xml = readFileSync(join(publicDir, 'sitemap.xml'), 'utf8')
  const robots = readFileSync(join(publicDir, 'robots.txt'), 'utf8')
  const scope = 'sitemap'
  const locs = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => match[1])
  const lastmods = [...xml.matchAll(/<lastmod>([^<]+)<\/lastmod>/g)].map((match) => match[1])
  want(scope, /^<\?xml version="1\.0" encoding="UTF-8"\?>/.test(xml.trim()), 'starts with an XML declaration')
  want(scope, (xml.match(/<urlset/g) ?? []).length === 1 && (xml.match(/<\/urlset>/) ?? []).length === 1, 'one urlset root')
  want(scope, (xml.match(/<url>/g) ?? []).length === (xml.match(/<\/url>/g) ?? []).length, 'url elements are balanced')
  want(scope, locs.length === lastmods.length, 'every url has a lastmod', `${locs.length} locs vs ${lastmods.length} lastmods`)
  want(scope, new Set(locs).size === locs.length, 'no duplicate <loc>')
  for (const loc of locs) {
    let ok = true
    try {
      const url = new URL(loc)
      ok = url.protocol === 'https:' && url.host === 'trialscope.noblechicken.me' && !url.hash && url.pathname !== ''
    } catch {
      ok = false
    }
    want(scope, ok, `absolute https URL on the canonical host: ${loc}`)
    want(scope, ROUTES.includes(new URL(loc).pathname), `${loc} is a real route`)
  }
  const stale = lastmods.filter((value) => {
    const date = new Date(`${value}T00:00:00Z`)
    return Number.isNaN(date.valueOf()) || date > new Date() || date < new Date('2026-12-01T00:00:00Z')
  })
  want(scope, stale.length === 0, 'lastmod values are real dates in range', stale.join(','))
  for (const route of ROUTES) {
    want(scope, locs.some((loc) => new URL(loc).pathname === route), `${route} is listed`)
  }
  // robots.txt
  const disallow = [...robots.matchAll(/^Disallow:\s*(\S*)/gm)].map((match) => match[1])
  const sitemapLine = robots.match(/^Sitemap:\s*(\S+)/m)?.[1]
  want('robots', sitemapLine === 'https://trialscope.noblechicken.me/sitemap.xml', 'points at the absolute sitemap URL', String(sitemapLine))
  want('robots', disallow.every((entry) => entry.startsWith('/api/')), 'only /api/ is disallowed', disallow.join(','))
  want('robots', !/Disallow:\s*\/assets/.test(robots) && !/Disallow:\s*\/\s*$/m.test(robots), 'assets and routes stay crawlable')
  want('robots', /^Allow:\s*\/\s*$/m.test(robots), 'Allow: / is present')
  results.sitemap = { locs, lastmods, disallow, sitemapLine }
}

/* ------------------------------------------------------------------- JSON-LD */
function auditJsonLd() {
  const html = readFileSync(join(...(distArg ? [resolve(distArg), 'index.html'] : [join(repoRoot, 'web', 'dist'), 'index.html'])), 'utf8')
  const scope = 'json-ld'
  const blocks = [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)]
  want(scope, blocks.length === 1, 'one JSON-LD block in the built shell', String(blocks.length))
  let data = null
  try {
    data = JSON.parse(blocks[0][1])
    pass(scope, 'block parses as JSON')
  } catch (error) {
    fail(scope, 'block parses as JSON', String(error))
    return
  }
  const nodes = data['@graph'] ?? [data]
  const types = nodes.map((node) => node['@type'])
  results.jsonld = { types, nodes }
  want(scope, data['@context'] === 'https://schema.org', 'uses the schema.org context', String(data['@context']))
  for (const node of nodes) {
    if (node.url) want(scope, String(node.url).startsWith('https://trialscope.noblechicken.me'), `${node['@type']} url is the production origin`, String(node.url))
  }
  const text = JSON.stringify(data)
  for (const banned of ['aggregateRating', 'medicalSpecialty', 'MedicalCondition', '"Drug"', 'reviewCount', 'founder']) {
    want(scope, !text.includes(banned), `no unsupported claim: ${banned}`)
  }
  const site = nodes.find((node) => node['@type'] === 'WebSite')
  want(scope, Boolean(site), 'declares WebSite')
  if (site) {
    want(scope, site.name === 'TrialScope', 'WebSite name is TrialScope', String(site.name))
    want(scope, site.inLanguage === 'en', 'WebSite inLanguage is en', String(site.inLanguage))
  }
  console.log(`json-ld types: ${types.join(', ')}`)
}

/* -------------------------------------------------------------------- states */
async function auditStates() {
  const scope = 'states'
  // 1. Search with no results (API reachable).
  await send('Network.setCacheDisabled', { cacheDisabled: false })
  await go('/', { settle: 1200 })
  await evaluate(`(() => {
    const input = document.getElementById('trial-search');
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
    setter.call(input, 'zzzqxjv');
    input.dispatchEvent(new Event('input', { bubbles: true }));
    document.querySelector('.search-bar form, form.search-bar, form')?.requestSubmit?.();
  })()`)
  await sleep(2500)
  const noResults = await evaluate(`JSON.stringify({
    text: document.querySelector('.results-empty')?.innerText ?? null,
    alert: document.querySelector('[role="alert"]')?.innerText ?? null,
    summary: document.querySelector('.results-header, [class*="results-header"]')?.innerText ?? null,
  })`)
  const empty = JSON.parse(noResults)
  results.states.noResults = empty
  want(scope, empty.text !== null, 'no-results query shows a "no matches" state', JSON.stringify(empty).slice(0, 160))

  // 2. Unknown client route.
  await go('/nope', { settle: 1200 })
  const notFound = JSON.parse(
    await evaluate(`JSON.stringify({
      h1: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()),
      bodyText: document.body.innerText.replace(/\\s+/g, ' ').trim().slice(0, 400),
      hasSearchField: Boolean(document.getElementById('trial-search')),
      links: [...document.querySelectorAll('main a')].map((a) => a.getAttribute('href')),
      title: document.title,
      canonical: document.querySelector('link[rel="canonical"]')?.getAttribute('href') ?? null,
      robots: document.querySelector('meta[name="robots"]')?.content ?? null,
      rendered: (document.getElementById('root')?.childElementCount ?? 0) > 0,
    })`),
  )
  results.states.notFound = notFound
  want(scope, notFound.rendered, '/nope renders something (no blank root)', String(notFound.rendered))

  // 3. API blocked on /info and on /.
  await send('Network.setBlockedURLs', { urls: ['*/api/*'] })
  await go('/info', { settle: 1500 })
  const infoBlocked = JSON.parse(
    await evaluate(`JSON.stringify({
      alert: document.querySelector('[role="alert"]')?.innerText ?? null,
      status: document.querySelector('[role="status"]')?.innerText ?? null,
      bodyText: document.body.innerText.replace(/\\s+/g, ' ').slice(0, 300),
    })`),
  )
  results.states.infoApiBlocked = infoBlocked
  want(scope, infoBlocked.alert !== null, '/info with the API blocked shows a visible error')

  await go('/', { settle: 1200 })
  await evaluate(`(() => {
    const input = document.getElementById('trial-search');
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
    setter.call(input, 'diabetes');
    input.dispatchEvent(new Event('input', { bubbles: true }));
    document.querySelector('form')?.requestSubmit?.();
  })()`)
  await sleep(2500)
  const searchBlocked = JSON.parse(
    await evaluate(`JSON.stringify({
      alert: document.querySelector('[role="alert"]')?.innerText ?? null,
      summary: document.body.innerText.replace(/\\s+/g, ' ').slice(0, 300),
    })`),
  )
  results.states.searchApiBlocked = searchBlocked
  want(scope, searchBlocked.alert !== null, '/ with the API blocked shows a visible error')
  await send('Network.setBlockedURLs', { urls: [] })

  // 4. Back/forward between routes.
  await go('/', { settle: 1200 })
  const seen = []
  for (const [label, selector, path] of [
    ['about', 'a[href="/about"]', '/about'],
    ['info', 'a[href="/info"]', '/info'],
    ['match', 'a[href="/match"]', '/match'],
  ]) {
    await evaluate(`document.querySelector('.site-nav a[href="${path}"]').click()`)
    await sleep(900)
    seen.push(
      JSON.parse(
        await evaluate(`JSON.stringify({
          label: ${JSON.stringify(label)},
          path: location.pathname,
          title: document.title,
          canonical: document.querySelector('link[rel="canonical"]')?.getAttribute('href') ?? null,
          h1: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()),
          current: document.querySelector('.site-nav [aria-current="page"]')?.textContent?.trim() ?? null,
        })`),
      ),
    )
  }
  await send('Runtime.evaluate', { expression: 'history.back()' })
  await sleep(900)
  const back = JSON.parse(
    await evaluate(`JSON.stringify({ path: location.pathname, title: document.title, h1: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()) })`),
  )
  await send('Runtime.evaluate', { expression: 'history.forward()' })
  await sleep(900)
  const forward = JSON.parse(
    await evaluate(`JSON.stringify({ path: location.pathname, title: document.title, h1: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()) })`),
  )
  results.states.history = { seen, back, forward }
  const titles = readStaticRoutes()
  for (const entry of seen) {
    const expected = ['about', 'info', 'match'].includes(entry.label)
      ? titles[entry.label].title
      : null
    want(scope, entry.path === `/${entry.label}`, `nav to ${entry.label} updates the path`, entry.path)
    want(scope, entry.current?.toLowerCase() === entry.label, `nav marks ${entry.label} current`, String(entry.current))
    want(scope, entry.title === expected, `${entry.label} title matches its route metadata`, `${entry.title} vs ${expected}`)
    want(scope, entry.canonical === `https://trialscope.noblechicken.me/${entry.label}`, `${entry.label} canonical matches`, String(entry.canonical))
  }
  want(scope, back.path === '/info', 'Back returns to the previous route', back.path)
  want(scope, forward.path === '/match', 'Forward returns to the next route', forward.path)
}

/* ------------------------------------------------------- prerendered shells */
async function auditShells() {
  const scope = 'shell'
  for (const route of SHELL_ROUTES) {
    if (!distArg) {
      const response = await fetch(base + route)
      const html = await response.text()
      const own = html.includes(`https://trialscope.noblechicken.me${route}"`)
      want(scope, own, `${route} serves a route-specific head`, html.match(/<link rel="canonical" href="([^"]+)"/)?.[1] ?? 'none')
      continue
    }
    const file = join(resolve(distArg), route.slice(1), 'index.html')
    want(scope, existsSync(file), `${route} has a prerendered shell`, file)
  }
  // With JavaScript disabled, what is actually visible?
  await send('Emulation.setScriptExecutionDisabled', { value: true })
  for (const route of ['/', '/about', '/info']) {
    await go(route, { settle: 300, scripts: false })
    const visible = JSON.parse(
      await evaluate(`JSON.stringify({
        text: document.body.innerText.replace(/\\s+/g, ' ').trim().slice(0, 160),
        rootChildren: document.getElementById('root')?.childElementCount ?? -1,
        h1: document.querySelectorAll('h1').length,
      })`),
    )
    results.static[`noscript${route}`] = visible
    note(`${route} with JS disabled: root children=${visible.rootChildren}, h1=${visible.h1}, text="${visible.text}"`)
  }
  await send('Emulation.setScriptExecutionDisabled', { value: false })
}

/* ---------------------------------------------------------------------- run */
const steps = []
if (!only.length || only.includes('meta')) steps.push(['meta', async () => { for (const route of ROUTES) await auditMetadata(route) }])
if (!only.length || only.includes('hydrated')) {
  steps.push(['hydrated', async () => {
    for (const [route, path] of [['search', '/'], ['match', '/match'], ['about', '/about'], ['info', '/info'], ['glossary', '/glossary']]) {
      await auditHydrated(path, route)
    }
  }])
}
if (!only.length || only.includes('files')) steps.push(['files', async () => { auditSitemap(); auditJsonLd() }])
if (!only.length || only.includes('shells')) steps.push(['shells', auditShells])
if (!only.length || only.includes('states')) steps.push(['states', auditStates])
if (!only.length || only.includes('perf')) {
  steps.push(['perf', async () => {
    for (const [path, width, height] of [['/', 1280, 900], ['/', 390, 844], ['/info', 1280, 900], ['/info', 390, 844]]) {
      await measure(path, width, height, `${path}@${width}`)
    }
    printPerf(results.perf, 'Cold-load timings')
  }])
}

for (const [name, run] of steps) {
  console.log(`\n=== ${name} ===`)
  try {
    await run()
  } catch (error) {
    fail(name, 'step threw', String(error?.stack ?? error))
  }
}

if (jsonPath) {
  const { writeFileSync } = await import('node:fs')
  writeFileSync(jsonPath, JSON.stringify(results, null, 2))
  console.log(`\nwrote ${jsonPath}`)
}

console.log(`\n${failures.length === 0 ? 'PASS' : `${failures.length} failure(s)`}`)
for (const line of failures) console.log(`  - ${line}`)

ws.close()
chrome.kill()
if (local) local.server.close()
process.exit(failures.length === 0 ? 0 : 1)
