#!/usr/bin/env node
/**
 * Broad UI auditor for TrialScope.
 *
 * Finds visual / geometric / interaction defects generically across routes,
 * viewport widths, themes and interaction states. No npm dependencies beyond
 * the existing axe-core (only Node 22+ and Chrome are required).
 *
 * Usage:
 *   node scripts/ui_audit.mjs                         # audit production
 *   node scripts/ui_audit.mjs --base http://localhost:8099
 *   node scripts/ui_audit.mjs --dist web/dist         # serve a build, then audit
 *   node scripts/ui_audit.mjs --dist web/dist --only trial-sheet --widths 390,1280 --themes dark
 *
 * Checks:
 *   1. horizontal overflow
 *   2. text clipping (overflow hidden/clip with content wider/taller)
 *   3. out-of-viewport visible elements
 *   4. overlapping text leaves and interactive controls
 *   5. touch targets < 24px at widths < 768 (WCAG 2.2 AA 2.5.8)
 *   6. focus-visible style probe + Tab order viewport/sticky-header coverage
 *   7. schematic SVG geometry invariants
 *   8. content integrity (images, names, duplicate ids, aria references)
 *   9. runtime (console errors/warnings, exceptions, CSP, failed same-origin requests)
 *  10. axe-core per state
 *  11. screenshots at 390 and 1280 in both themes
 */
import { spawn } from 'node:child_process'
import {
  createReadStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, extname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const args = process.argv.slice(2)
const arg = (name, fallback) => {
  const index = args.indexOf(name)
  return index === -1 ? fallback : args[index + 1]
}
const hasFlag = (name) => args.includes(name)

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.xml': 'application/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
}
const staticRoutes = JSON.parse(
  readFileSync(join(root, 'web', 'src', 'lib', 'staticRoutes.json'), 'utf8'),
)
const shells = new Set(
  (Array.isArray(staticRoutes)
    ? staticRoutes
    : staticRoutes.routes ?? Object.values(staticRoutes)
  ).map((route) => (typeof route === 'string' ? route : route.path ?? route.route)),
)

/** Serves a built `dist` directory with the CDN function's routing rules. */
function serveDist(distDir) {
  const dist = resolve(root, distDir)
  if (!existsSync(join(dist, 'index.html'))) {
    console.error(`ui_audit: ${dist} has no index.html; run the build first`)
    process.exit(2)
  }
  const apiOrigin = (arg('--api', 'https://trialscope.noblechicken.me')).replace(/\/+$/, '')
  const resolveFile = (urlPath) => {
    const clean = decodeURIComponent(urlPath.split('?')[0])
    const direct = join(dist, clean)
    if (clean !== '/' && existsSync(direct) && statSync(direct).isFile()) return direct
    const shell = join(dist, clean.replace(/\/+$/, ''), 'index.html')
    if (clean !== '/' && shells.has(clean.replace(/\/+$/, '')) && existsSync(shell)) return shell
    return join(dist, 'index.html')
  }
  return new Promise((resolvePromise) => {
    // The matrix revisits the same search/trial/stats endpoints from many
    // widths and themes. Cache successful GETs so the production rate limiter
    // is not hammered once per matrix cell, and so the audit is fast enough to
    // finish. POSTs are never cached.
    const getCache = new Map()
    const server = createServer(async (request, response) => {
      const url = request.url ?? '/'
      if (url.startsWith('/api/')) {
        const method = request.method ?? 'GET'
        const cacheable = method === 'GET' && getCache.has(url)
        if (cacheable) {
          const cached = getCache.get(url)
          response.writeHead(cached.status, {
            'content-type': cached.type,
            'cache-control': 'no-store',
            'x-ui-audit-cache': 'hit',
          })
          response.end(cached.body)
          return
        }
        try {
          const chunks = []
          for await (const chunk of request) chunks.push(chunk)
          const upstream = await fetch(apiOrigin + url, {
            method,
            headers: {
              accept: request.headers.accept ?? 'application/json',
              'content-type': request.headers['content-type'] ?? 'application/json',
            },
            body: ['GET', 'HEAD'].includes(method)
              ? undefined
              : Buffer.concat(chunks),
          })
          const body = Buffer.from(await upstream.arrayBuffer())
          const type = upstream.headers.get('content-type') ?? 'application/json'
          if (method === 'GET' && upstream.status === 200) {
            getCache.set(url, { status: upstream.status, type, body })
          }
          response.writeHead(upstream.status, {
            'content-type': type,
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
      response.writeHead(200, {
        'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
        'cache-control': 'no-store',
      })
      createReadStream(file).pipe(response)
    })
    server.listen(0, '127.0.0.1', () => {
      const { port: bound } = server.address()
      console.log(`ui_audit: serving ${dist} on http://127.0.0.1:${bound} (api -> ${apiOrigin})`)
      resolvePromise({ server, origin: `http://127.0.0.1:${bound}` })
    })
  })
}

const distArg = arg('--dist', '')
const local = distArg ? await serveDist(distArg) : null
const base = (arg('--base', local ? local.origin : 'https://trialscope.noblechicken.me')).replace(/\/+$/, '')
const apiOrigin = (arg('--api', 'https://trialscope.noblechicken.me')).replace(/\/+$/, '')
const onlyFilter = arg('--only', '')
const widthFilter = arg('--widths', '')
const themeFilter = arg('--themes', '')
const noShots = hasFlag('--no-shots')

let apiAvailable = false
try {
  const probe = await fetch(`${apiOrigin}/api/v1/stats`, {
    signal: AbortSignal.timeout(8000),
    headers: { accept: 'application/json' },
  })
  apiAvailable = probe.ok
} catch {
  apiAvailable = false
}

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
  console.error('ui_audit: no Chrome found; pass --chrome or set CHROME_PATH')
  process.exit(2)
}

const axeSource = readFileSync(
  join(root, 'web', 'node_modules', 'axe-core', 'axe.min.js'),
  'utf8',
)
const profile = mkdtempSync(join(tmpdir(), 'trialscope-ui-audit-'))
const port = 9950 + Math.floor(Math.random() * 40)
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

const sleep = (ms) => new Promise((resolvePromise) => setTimeout(resolvePromise, ms))
let ready = false
for (let i = 0; i < 80; i += 1) {
  try {
    const response = await fetch(`http://127.0.0.1:${port}/json/version`)
    if (response.ok) {
      ready = true
      break
    }
  } catch {}
  await sleep(150)
}
if (!ready) {
  chrome.kill()
  console.error('ui_audit: Chrome debugging endpoint did not start')
  process.exit(2)
}

const target = await (
  await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })
).json()
const ws = new WebSocket(target.webSocketDebuggerUrl)
await new Promise((resolvePromise, reject) => {
  ws.onopen = resolvePromise
  ws.onerror = reject
})

let nextId = 0
const pending = new Map()
let loadCount = 0
let capture = null
const requestUrls = new Map()
const baseOrigin = new URL(base).origin

function freshCapture() {
  return {
    console: [],
    exceptions: [],
    csp: [],
    network: [],
    httpErrors: [],
    apiRequestFailed: false,
  }
}
capture = freshCapture()

function sameOrigin(url) {
  try {
    return new URL(url).origin === baseOrigin
  } catch {
    return false
  }
}
function pushUnique(list, item) {
  if (!list.some((entry) => entry === item)) list.push(item)
}

ws.onmessage = (event) => {
  const message = JSON.parse(event.data)
  if (message.id) {
    const settle = pending.get(message.id)
    pending.delete(message.id)
    if (settle) settle(message)
    return
  }
  const { method, params } = message
  if (method === 'Page.loadEventFired') {
    loadCount += 1
    return
  }
  if (method === 'Log.entryAdded') {
    const entry = params.entry
    const text = entry.text ?? ''
    if (/Content Security Policy|CSP/i.test(text)) {
      pushUnique(capture.csp, text)
    } else if (entry.level === 'error' || entry.level === 'warning') {
      pushUnique(capture.console, `${entry.level}: ${text}${entry.url ? ` (${entry.url})` : ''}`)
    }
    return
  }
  if (method === 'Runtime.consoleAPICalled') {
    if (['error', 'warning', 'assert'].includes(params.type)) {
      const text = params.args
        .map((a) => a.value ?? a.description ?? a.title ?? '')
        .join(' ')
        .trim()
      if (text) pushUnique(capture.console, `${params.type}: ${text}`)
    }
    return
  }
  if (method === 'Runtime.exceptionThrown') {
    const details = params.exceptionDetails
    const text =
      details.exception?.description || details.text || 'Uncaught exception'
    pushUnique(capture.exceptions, String(text).split('\n')[0])
    return
  }
  if (method === 'Network.requestWillBeSent') {
    requestUrls.set(params.requestId, params.request.url)
    return
  }
  if (method === 'Network.loadingFailed') {
    const errorText = params.errorText ?? ''
    if (/ERR_ABORTED|ERR_CANCELED/i.test(errorText)) return
    const url = requestUrls.get(params.requestId) ?? ''
    if (url && sameOrigin(url)) {
      pushUnique(capture.network, `FAILED ${url} (${errorText})`)
      if (url.includes('/api/')) capture.apiRequestFailed = true
    }
    return
  }
  if (method === 'Network.responseReceived') {
    const { url, status } = params.response
    if (status >= 400 && sameOrigin(url)) {
      pushUnique(capture.httpErrors, `HTTP ${status} ${url.replace(baseOrigin, '')}`)
      if (url.includes('/api/')) capture.apiRequestFailed = true
    }
  }
}

function send(method, params = {}) {
  return new Promise((resolvePromise, reject) => {
    const id = ++nextId
    pending.set(id, (message) => {
      if (message.error) reject(new Error(`${method}: ${JSON.stringify(message.error)}`))
      else resolvePromise(message.result)
    })
    ws.send(JSON.stringify({ id, method, params }))
  })
}
async function evaluate(expression, awaitPromise = false) {
  const result = await send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise,
  })
  if (result.exceptionDetails) {
    const description =
      result.exceptionDetails.exception?.description ||
      result.exceptionDetails.text ||
      'evaluation error'
    throw new Error(`ui_audit evaluate failed: ${description}`)
  }
  return result.result.value
}

await send('Page.enable')
await send('Runtime.enable')
await send('Log.enable')
await send('Network.enable')
await send('Page.addScriptToEvaluateOnNewDocument', { source: axeSource })
await send('Page.addScriptToEvaluateOnNewDocument', {
  source: `(() => {
    window.__uiAudit = { csp: [], rejections: [] };
    document.addEventListener('securitypolicyviolation', (e) => {
      window.__uiAudit.csp.push([
        e.violatedDirective || '',
        e.blockedURI || '',
        e.sourceFile || '',
      ].join(' ').trim());
    });
    window.addEventListener('unhandledrejection', (e) => {
      window.__uiAudit.rejections.push(String((e.reason && e.reason.stack) || e.reason));
    });
    const setValue = (el, value) => {
      const proto = el instanceof HTMLSelectElement
        ? HTMLSelectElement.prototype
        : el instanceof HTMLTextAreaElement
          ? HTMLTextAreaElement.prototype
          : HTMLInputElement.prototype;
      const descriptor = Object.getOwnPropertyDescriptor(proto, 'value');
      if (descriptor && descriptor.set) descriptor.set.call(el, value);
      else el.value = value;
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    };
    const shown = (el) => {
      const rect = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      return rect.width > 0 && rect.height > 0 && cs.display !== 'none' && cs.visibility !== 'hidden';
    };
    window.__uiAuditHelpers = {
      setFieldByLabel(text, value) {
        const wanted = text.toLowerCase();
        const label = [...document.querySelectorAll('label')].find((candidate) =>
          (candidate.textContent || '').trim().toLowerCase().includes(wanted),
        );
        if (!label) return false;
        const id = label.getAttribute('for');
        const el = id ? document.getElementById(id) : null;
        if (!el) return false;
        setValue(el, value);
        return true;
      },
      clickText(text) {
        const wanted = text.toLowerCase();
        const el = [...document.querySelectorAll('button, [role="button"], a')].find(
          (candidate) =>
            shown(candidate) &&
            !candidate.disabled &&
            (candidate.textContent || '').trim().toLowerCase().includes(wanted),
        );
        if (!el) return false;
        el.click();
        return true;
      },
    };
  })();`,
})

const failures = []
const failureGroups = new Map()
const skipped = []
const statesRun = []
let currentContext = null

function formatNumber(value) {
  return Math.round(Number(value || 0) * 10) / 10
}
function sanitizeRect(rect) {
  if (!rect) return { x: 0, y: 0, width: 0, height: 0 }
  const left = rect.x ?? rect.left ?? 0
  const top = rect.y ?? rect.top ?? 0
  const width = rect.width ?? (rect.right !== undefined && rect.left !== undefined ? rect.right - rect.left : 0)
  const height = rect.height ?? (rect.bottom !== undefined && rect.top !== undefined ? rect.bottom - rect.top : 0)
  return {
    x: formatNumber(left),
    y: formatNumber(top),
    width: formatNumber(width),
    height: formatNumber(height),
  }
}
function addFailure(check, message, fields = {}) {
  const failure = {
    check,
    route: currentContext?.route ?? '',
    width: currentContext?.width ?? null,
    height: currentContext?.height ?? null,
    theme: currentContext?.theme ?? '',
    state: currentContext?.state ?? '',
    selector: fields.selector ?? 'html',
    rect: sanitizeRect(fields.rect),
    text: (fields.text ?? '').slice(0, 120),
    message,
    ...(fields.extra ? { detail: fields.extra } : {}),
  }
  failures.push(failure)
  // Console output is grouped after the run: class + selector + aria attribute
  // identify one cause, so a matrix of repeats becomes one counted line. The
  // JSON report keeps every occurrence with its full context.
  const attribute = fields.extra?.attribute ?? ''
  const key = `${check}|${failure.selector}|${attribute}`
  const existing = failureGroups.get(key)
  if (existing) {
    existing.count += 1
    existing.contexts.add(
      `${failure.state} ${failure.route} ${failure.width}/${failure.theme}`,
    )
  } else {
    failureGroups.set(key, {
      check,
      selector: failure.selector,
      attribute,
      message,
      rect: failure.rect,
      text: failure.text,
      count: 1,
      contexts: new Set([
        `${failure.state} ${failure.route} ${failure.width}/${failure.theme}`,
      ]),
      extra: fields.extra ?? null,
    })
  }
}

function printFailureGroups() {
  for (const group of failureGroups.values()) {
    const contexts = [...group.contexts]
    const sample = contexts[0]
    const more = contexts.length > 1 ? ` (+${contexts.length - 1} more states)` : ''
    console.log(
      `FAIL (${group.count}x) [${sample}${more}] ${group.check}: ${group.message}` +
        ` | selector=${group.selector}` +
        (group.attribute ? ` attribute=${group.attribute}` : '') +
        ` rect=${JSON.stringify(group.rect)} text=${JSON.stringify(group.text)}`,
    )
  }
}

async function waitUntil(probe, timeoutMs = 8000, intervalMs = 100) {
  const started = Date.now()
  let last = null
  while (Date.now() - started < timeoutMs) {
    try {
      last = await probe()
      if (last) return last
    } catch {}
    await sleep(intervalMs)
  }
  return last
}

async function goto(path, { width, height, theme, motion = 'reduce' }) {
  await send('Emulation.setDeviceMetricsOverride', {
    width,
    height,
    deviceScaleFactor: 1,
    mobile: width < 600,
  })
  await send('Emulation.setEmulatedMedia', {
    features: [
      { name: 'prefers-color-scheme', value: theme },
      { name: 'prefers-reduced-motion', value: motion },
    ],
  })
  const before = loadCount
  // A navigation whose only difference is the fragment can be same-document:
  // React keeps the previous results on screen and the state probe can read
  // stale DOM. A unique query value on hash states forces a fresh document
  // without changing the pathname or hash the app reads.
  let url = base + path
  if (path.includes('#')) {
    const [beforeHash, hash] = path.split('#')
    const separator = beforeHash.includes('?') ? '&' : '?'
    url = `${base}${beforeHash}${separator}ui_audit=${Date.now()}#${hash}`
  }
  const result = await send('Page.navigate', { url })
  if (result && result.loaderId === undefined) {
    await send('Page.reload', { ignoreCache: true })
  }
  const loaded = await waitUntil(async () => loadCount > before, 2000, 30)
  if (!loaded) {
    const retryFrom = loadCount
    await send('Page.reload', { ignoreCache: true })
    await waitUntil(async () => loadCount > retryFrom, 12000, 30)
  }
  await sleep(80)
}
async function waitForReady() {
  await waitUntil(
    async () =>
      await evaluate(`(() => {
        const loading = [...document.querySelectorAll('[role="status"]')].some((el) =>
          /Loading page/i.test(el.textContent || ''),
        );
        return document.readyState === 'complete' && !loading && !!document.querySelector('main');
      })()`),
    10000,
    100,
  )
  try {
    await evaluate(
      `document.fonts && document.fonts.ready ? document.fonts.ready.then(() => true) : true`,
      true,
    )
  } catch {}
  await sleep(120)
}

async function getTextSnapshot() {
  return await evaluate(`(document.body.innerText || '').replace(/\\s+/g, ' ').trim().slice(0, 60)`)
}

async function screenshot(name) {
  if (noShots) return
  const { data } = await send('Page.captureScreenshot', { format: 'png' })
  const dir = join(root, 'qa-shots')
  mkdirSync(dir, { recursive: true })
  const file = join(dir, `${name}.png`)
  writeFileSync(file, Buffer.from(data, 'base64'))
}

/**
 * Runs every in-page check and returns a plain JSON object.
 * Must remain self-contained: it is serialized with Function#toString().
 */
function auditInPage() {
  const XHTML = 'http://www.w3.org/1999/xhtml'
  const SKIP_TAGS = new Set([
    'SCRIPT',
    'STYLE',
    'NOSCRIPT',
    'TEMPLATE',
    'HEAD',
    'META',
    'LINK',
    'TITLE',
  ])
  const norm = (value) => (value || '').replace(/\s+/g, ' ').trim()
  const round = (value) => Math.round(Number(value || 0) * 10) / 10
  const rectObj = (r) => ({
    x: round(r.left),
    y: round(r.top),
    width: round(r.width),
    height: round(r.height),
    left: round(r.left),
    top: round(r.top),
    right: round(r.right),
    bottom: round(r.bottom),
  })
  const roundRect = (r) => ({
    x: round(r.left),
    y: round(r.top),
    width: round(r.width),
    height: round(r.height),
  })
  function cssPath(el) {
    if (!(el instanceof Element)) return String(el)
    if (el.id) {
      try {
        if (document.querySelectorAll('#' + CSS.escape(el.id)).length === 1) {
          return '#' + CSS.escape(el.id)
        }
      } catch {}
    }
    const parts = []
    let node = el
    while (node && node.nodeType === 1 && parts.length < 4) {
      if (node.id) {
        parts.unshift('#' + CSS.escape(node.id))
        break
      }
      let part = node.tagName.toLowerCase()
      const classes = [...node.classList].slice(0, 3)
      if (classes.length > 0) {
        part += classes.map((c) => '.' + CSS.escape(c)).join('')
      }
      if (node.parentElement) {
        const siblings = [...node.parentElement.children].filter(
          (s) => s.tagName === node.tagName,
        )
        if (siblings.length > 1) {
          part += `:nth-of-type(${siblings.indexOf(node) + 1})`
        }
      }
      parts.unshift(part)
      node = node.parentElement
      if (!node || node === document.body || node === document.documentElement) break
    }
    return parts.join(' > ')
  }

  const styleCache = new Map()
  const csOf = (el) => {
    let cs = styleCache.get(el)
    if (!cs) {
      cs = getComputedStyle(el)
      styleCache.set(el, cs)
    }
    return cs
  }
  const visibilityCache = new Map()
  const rectCache = new Map()
  const rectOf = (el) => {
    let r = rectCache.get(el)
    if (!r) {
      r = el.getBoundingClientRect()
      rectCache.set(el, r)
    }
    return r
  }
  function visible(el) {
    if (!el || el.nodeType !== 1) return false
    if (visibilityCache.has(el)) return visibilityCache.get(el)
    let result = true
    if (SKIP_TAGS.has(el.tagName)) result = false
    const cs = result ? csOf(el) : null
    if (
      result &&
      (cs.display === 'none' ||
        cs.visibility === 'hidden' ||
        cs.visibility === 'collapse' ||
        parseFloat(cs.opacity) <= 0.01 ||
        el.hasAttribute('hidden') ||
        el.classList.contains('visually-hidden'))
    ) {
      result = false
    }
    // The clip-rect pattern is the accessible way to remove a legend from
    // sight without removing it from the accessibility tree. Its layout
    // box still exists and must not take part in overlap/clipping checks.
    if (result) {
      const clip = cs.clip
      if (
        clip &&
        clip !== 'auto' &&
        /rect\(\s*0(?:px)?[\s,]+0(?:px)?[\s,]+0(?:px)?[\s,]+0(?:px)?\s*\)/.test(clip)
      ) {
        result = false
      }
      const clipPath = cs.clipPath
      if (clipPath && /inset\(\s*(?:50|100)%/.test(clipPath)) result = false
    }
    if (result) {
      const details = el.closest('details')
      if (details && !details.open && !el.closest('summary')) result = false
    }
    if (result && el.parentElement && el !== document.body) {
      if (!visible(el.parentElement)) result = false
    }
    if (result) {
      const r = rectOf(el)
      if (r.width <= 0 || r.height <= 0) result = false
    }
    visibilityCache.set(el, result)
    return result
  }
  const isAriaHidden = (el) => !!el.closest('[aria-hidden="true"]')
  const isOffscreenSkipLink = (el) => {
    const link = el.closest('.skip-link')
    if (!link) return false
    try {
      return !link.matches(':focus')
    } catch {
      return true
    }
  }
  const inScrollableX = (el) => {
    let node = el.parentElement
    while (node && node !== document.documentElement) {
      const cs = csOf(node)
      if (
        (cs.overflowX === 'auto' || cs.overflowX === 'scroll') &&
        node.scrollWidth > node.clientWidth + 1
      ) {
        return true
      }
      node = node.parentElement
    }
    return false
  }
  const nearestPositioned = (el) => {
    let node = el.parentElement
    while (node && node !== document.body && node !== document.documentElement) {
      if (csOf(node).position !== 'static') return node
      node = node.parentElement
    }
    return null
  }

  const all = [...document.body.querySelectorAll('*')].filter(
    (el) => !SKIP_TAGS.has(el.tagName),
  )
  const visibleElements = all.filter((el) => visible(el))
  // A modal backdrop is a full-viewport overlay: content behind it is still in
  // the DOM but cannot be seen or reached. Audit only the overlay's subtree in
  // states like the trial sheet, otherwise every header/result text pair
  // "overlaps" the dialog that visually covers it.
  const overlays = all.filter((el) => {
    const cs = csOf(el)
    if (cs.position !== 'fixed' && cs.position !== 'absolute') return false
    const r = rectOf(el)
    if (r.width < window.innerWidth - 2 || r.height < window.innerHeight - 2) return false
    if (
      cs.display === 'none' ||
      cs.visibility === 'hidden' ||
      parseFloat(cs.opacity) <= 0.01 ||
      cs.pointerEvents === 'none'
    ) {
      return false
    }
    return true
  })
  const occludedByOverlay = (el) =>
    overlays.some((overlay) => overlay !== el && !overlay.contains(el) && !el.contains(overlay))
  // Partial overlays (the reference panel over the trial sheet) cover only
  // part of the page. Hit-test a few points inside the element; when every
  // point lands in the same foreign positioned layer, the element is visually
  // covered and its overlap with that layer is not a text-collision defect.
  const positionedOwner = (node) => {
    let current = node
    let owner = null
    while (current && current !== document.body && current !== document.documentElement) {
      const cs = csOf(current)
      if (
        (cs.position === 'fixed' || cs.position === 'absolute') &&
        parseFloat(cs.opacity) > 0.01
      ) {
        owner = current
      }
      current = current.parentElement
    }
    return owner
  }
  const occludedByHitTest = (el) => {
    const r = rectOf(el)
    if (r.width <= 0 || r.height <= 0) return false
    const insetX = Math.min(4, r.width / 2)
    const insetY = Math.min(4, r.height / 2)
    const points = [
      [r.left + r.width / 2, r.top + r.height / 2],
      [r.left + insetX, r.top + insetY],
      [r.right - insetX, r.top + insetY],
      [r.left + insetX, r.bottom - insetY],
      [r.right - insetX, r.bottom - insetY],
    ].filter(
      ([x, y]) =>
        x >= 0 && x <= window.innerWidth - 1 && y >= 0 && y <= window.innerHeight - 1,
    )
    if (points.length === 0) return false
    let foreignOwner = null
    for (const [x, y] of points) {
      const top = document.elementFromPoint(x, y)
      if (!top) return false
      if (top === el || el.contains(top) || top.contains(el)) return false
      const owner = positionedOwner(top)
      if (!owner) return false
      if (foreignOwner && foreignOwner !== owner) return false
      foreignOwner = owner
    }
    return foreignOwner !== null
  }
  // Positioned opaque layers (the reference panel, modal backdrop, popovers)
  // cover content underneath them even when their geometry is only partial.
  const coveringLayers = all.filter((el) => {
    const cs = csOf(el)
    if (cs.position !== 'fixed' && cs.position !== 'absolute') return false
    const zIndex = Number(cs.zIndex)
    if (!Number.isFinite(zIndex) || zIndex < 10) return false
    if (
      cs.display === 'none' ||
      cs.visibility === 'hidden' ||
      parseFloat(cs.opacity) <= 0.01
    ) {
      return false
    }
    const r = rectOf(el)
    if (r.width * r.height < 5000) return false
    const background = cs.backgroundColor
    const transparent =
      !background ||
      background === 'transparent' ||
      /rgba\([^)]*,\s*0(?:\.0+)?\s*\)$/.test(background)
    const hasShadow = cs.boxShadow && cs.boxShadow !== 'none'
    return !transparent || hasShadow
  })
  const coveredByLayer = (el) => {
    const r = rectOf(el)
    if (r.width <= 0 || r.height <= 0) return false
    return coveringLayers.some((layer) => {
      if (layer === el || layer.contains(el) || el.contains(layer)) return false
      const lr = rectOf(layer)
      const overlapWidth =
        Math.min(r.right, lr.right) - Math.max(r.left, lr.left)
      const overlapHeight =
        Math.min(r.bottom, lr.bottom) - Math.max(r.top, lr.top)
      if (overlapWidth <= 0 || overlapHeight <= 0) return false
      // A substantial part of the element sits under an opaque layer. The
      // layer defines what the reader sees there, so its text overlapping the
      // covered fragment is not a collision defect.
      return (
        (overlapWidth * overlapHeight) / (r.width * r.height) >= 0.25
      )
    })
  }
  const occluded = (el) =>
    occludedByOverlay(el) || coveredByLayer(el) || occludedByHitTest(el)

  // ---------------------------------------------------------------- 1/3. overflow / out of viewport
  const docEl = document.documentElement
  const bodyEl = document.body
  const viewportWidth = docEl.clientWidth
  const overflow = {
    overflow: docEl.scrollWidth > docEl.clientWidth,
    scrollWidth: docEl.scrollWidth,
    clientWidth: docEl.clientWidth,
    bodyScrollWidth: bodyEl.scrollWidth,
    bodyClientWidth: bodyEl.clientWidth,
    text: norm(bodyEl.innerText).slice(0, 80),
  }
  const outOfViewport = []
  for (const el of visibleElements) {
    if (el === docEl || el === bodyEl) continue
    if (isAriaHidden(el)) continue
    if (isOffscreenSkipLink(el)) continue
    if (occluded(el)) continue
    const r = rectOf(el)
    if (r.width <= 0 || r.height <= 0) continue
    if (r.right <= viewportWidth + 1 && r.left >= -1) continue
    const cs = csOf(el)
    if (cs.position === 'fixed' && (r.right <= 1 || r.left >= viewportWidth - 1)) continue
    if (inScrollableX(el)) continue
    outOfViewport.push({
      selector: cssPath(el),
      rect: rectObj(r),
      text: norm(el.textContent).slice(0, 70),
      overflowLeft: round(Math.max(0, -r.left)),
      overflowRight: round(Math.max(0, r.right - viewportWidth)),
    })
  }

  // ---------------------------------------------------------------- text leaves
  const ownsDirectText = (el) => {
    for (const node of el.childNodes) {
      if (node.nodeType === 3 && node.textContent.trim() !== '') return true
    }
    return false
  }
  const isLeafText = (el) => {
    if (el.namespaceURI !== XHTML) return false
    if (!visible(el)) return false
    if (!ownsDirectText(el)) return false
    const parent = el.parentElement
    if (
      parent &&
      (parent.tagName === 'MARK' ||
        /\b(highlight|criterion-mark|term-mark|mark)\b/.test(parent.className || ''))
    ) {
      return false
    }
    for (const child of el.children) {
      if (SKIP_TAGS.has(child.tagName)) continue
      if (child.closest('[aria-hidden="true"]') || child.classList.contains('visually-hidden')) {
        continue
      }
      if (norm(child.textContent) !== '' && visible(child)) return false
    }
    return true
  }
  const textLeaves = []
  for (const el of visibleElements) {
    if (isOffscreenSkipLink(el)) continue
    if (occluded(el)) continue
    if (!isLeafText(el)) continue
    // Measure the text itself, not the element's layout box: a wide block
    // heading can span under a side panel while its glyphs stop at the column
    // edge, and an element box would report a collision that no text has.
    let fragments = []
    try {
      const range = document.createRange()
      range.selectNodeContents(el)
      fragments = [...range.getClientRects()]
        .filter((r) => r.width > 0 && r.height > 0)
        .map(rectObj)
    } catch {
      fragments = []
    }
    if (fragments.length === 0) {
      fragments = [...el.getClientRects()]
        .filter((r) => r.width > 0 && r.height > 0)
        .map(rectObj)
    }
    if (fragments.length === 0) {
      const r = rectOf(el)
      if (r.width > 0 && r.height > 0) fragments.push(rectObj(r))
    }
    if (fragments.length === 0) continue
    const box = {
      left: Math.min(...fragments.map((f) => f.left)),
      top: Math.min(...fragments.map((f) => f.top)),
      right: Math.max(...fragments.map((f) => f.right)),
      bottom: Math.max(...fragments.map((f) => f.bottom)),
    }
    textLeaves.push({
      el,
      selector: cssPath(el),
      text: norm(el.textContent).slice(0, 80),
      fragments,
      box,
      ariaHidden: isAriaHidden(el),
    })
  }

  // ---------------------------------------------------------------- 2. text clipping
  const clipping = []
  for (const el of visibleElements) {
    if (el.namespaceURI !== XHTML) continue
    if (el === docEl || el === bodyEl) continue
    if (el.closest('.visually-hidden')) continue
    if (isOffscreenSkipLink(el)) continue
    if (occluded(el)) continue
    if (['INPUT', 'SELECT', 'TEXTAREA', 'OPTION', 'SVG'].includes(el.tagName)) continue
    const cs = csOf(el)
    const overflowX = cs.overflowX
    const overflowY = cs.overflowY
    const clipX = (overflowX === 'hidden' || overflowX === 'clip') && el.scrollWidth > el.clientWidth + 1
    const clipY = (overflowY === 'hidden' || overflowY === 'clip') && el.scrollHeight > el.clientHeight + 1
    if (!clipX && !clipY) continue
    const text = norm(el.textContent)
    if (!text) continue
    const r = rectOf(el)
    if (r.width <= 1 || r.height <= 1) continue
    const scrollableX = inScrollableX(el)
    let textOverflowsX = false
    let textOverflowsY = false
    // Direct text nodes: measure their range boxes.
    for (const node of el.childNodes) {
      if (node.nodeType !== 3 || node.textContent.trim() === '') continue
      const range = document.createRange()
      range.selectNodeContents(node)
      const rects = [...range.getClientRects()].filter((rr) => rr.width > 0 && rr.height > 0)
      for (const rr of rects) {
        if (rr.right > r.right + 1 || rr.left < r.left - 1) textOverflowsX = true
        if (rr.bottom > r.bottom + 1 || rr.top < r.top - 1) textOverflowsY = true
      }
    }
    // Descendant text leaves clipped by this container.
    for (const leaf of textLeaves) {
      if (leaf.el === el) continue
      if (!el.contains(leaf.el)) continue
      if (leaf.box.right > r.right + 1 || leaf.box.left < r.left - 1) textOverflowsX = true
      if (leaf.box.bottom > r.bottom + 1 || leaf.box.top < r.top - 1) textOverflowsY = true
    }
    if ((clipX && textOverflowsX && !scrollableX) || (clipY && textOverflowsY)) {
      clipping.push({
        selector: cssPath(el),
        rect: rectObj(r),
        text: text.slice(0, 80),
        axis: clipX && textOverflowsX && !scrollableX ? 'x' : 'y',
        scrollWidth: el.scrollWidth,
        clientWidth: el.clientWidth,
        scrollHeight: el.scrollHeight,
        clientHeight: el.clientHeight,
      })
    }
  }

  // ---------------------------------------------------------------- 4. overlaps
  const intersects = (a, b) => {
    const left = Math.max(a.left, b.left)
    const top = Math.max(a.top, b.top)
    const right = Math.min(a.right, b.right)
    const bottom = Math.min(a.bottom, b.bottom)
    const width = right - left
    const height = bottom - top
    if (width > 2 && height > 2) {
      return { x: round(left), y: round(top), width: round(width), height: round(height) }
    }
    return null
  }
  const textOverlaps = []
  for (let i = 0; i < textLeaves.length; i += 1) {
    const a = textLeaves[i]
    for (let j = i + 1; j < textLeaves.length; j += 1) {
      const b = textLeaves[j]
      if (a.el.contains(b.el) || b.el.contains(a.el)) continue
      if (
        a.box.right <= b.box.left + 2 ||
        a.box.left >= b.box.right - 2 ||
        a.box.bottom <= b.box.top + 2 ||
        a.box.top >= b.box.bottom - 2
      ) {
        continue
      }
      let best = null
      for (const fa of a.fragments) {
        for (const fb of b.fragments) {
          const hit = intersects(fa, fb)
          if (hit && (!best || hit.width * hit.height > best.width * best.height)) best = hit
        }
      }
      if (!best) continue
      if (a.ariaHidden !== b.ariaHidden) {
        const ca = nearestPositioned(a.el)
        const cb = nearestPositioned(b.el)
        if (ca !== null && ca === cb) continue
      }
      textOverlaps.push({
        a: a.selector,
        b: b.selector,
        textA: a.text,
        textB: b.text,
        rect: best,
      })
    }
  }

  const CONTROL_SELECTOR =
    'button, a[href], input:not([type="hidden"]), select, textarea, [role="button"], [tabindex]:not([tabindex="-1"])'
  const controlEls = []
  const seenControls = new Set()
  for (const el of document.querySelectorAll(CONTROL_SELECTOR)) {
    if (seenControls.has(el)) continue
    seenControls.add(el)
    if (!visible(el)) continue
    if (isOffscreenSkipLink(el)) continue
    if (occluded(el)) continue
    if (el === docEl || el === bodyEl) continue
    controlEls.push(el)
  }
  const controls = controlEls.map((el) => {
    const r = rectOf(el)
    const fragments = [...el.getClientRects()]
      .filter((rr) => rr.width > 0 && rr.height > 0)
      .map(rectObj)
    if (fragments.length === 0) fragments.push(rectObj(r))
    return {
      el,
      selector: cssPath(el),
      text:
        norm(
          el.getAttribute('aria-label') ||
            el.textContent ||
            el.getAttribute('value') ||
            '',
        ).slice(0, 70),
      rect: rectObj(r),
      fragments,
      ariaHidden: isAriaHidden(el),
    }
  })
  const controlOverlaps = []
  for (let i = 0; i < controls.length; i += 1) {
    const a = controls[i]
    for (let j = i + 1; j < controls.length; j += 1) {
      const b = controls[j]
      if (a.el.contains(b.el) || b.el.contains(a.el)) continue
      if (
        a.rect.right <= b.rect.left + 2 ||
        a.rect.left >= b.rect.right - 2 ||
        a.rect.bottom <= b.rect.top + 2 ||
        a.rect.top >= b.rect.bottom - 2
      ) {
        continue
      }
      let best = null
      for (const fa of a.fragments) {
        for (const fb of b.fragments) {
          const hit = intersects(fa, fb)
          if (hit && (!best || hit.width * hit.height > best.width * best.height)) best = hit
        }
      }
      if (!best) continue
      if (a.ariaHidden !== b.ariaHidden) {
        const ca = nearestPositioned(a.el)
        const cb = nearestPositioned(b.el)
        if (ca !== null && ca === cb) continue
      }
      controlOverlaps.push({
        a: a.selector,
        b: b.selector,
        textA: a.text,
        textB: b.text,
        rect: best,
      })
    }
  }

  // ---------------------------------------------------------------- 5. touch targets
  // The hit area is not always the element rect: an associated label makes an
  // input's whole label clickable, and a positioned ::before/::after can
  // deliberately extend an inline control without moving its line box (the
  // trial term links do exactly that). Measure the effective target before
  // comparing with 24x24, otherwise compliant controls look too small.
  const effectiveTargetRect = (el, base) => {
    let left = base.left
    let top = base.top
    let right = base.right
    let bottom = base.bottom
    const union = (r) => {
      left = Math.min(left, r.left)
      top = Math.min(top, r.top)
      right = Math.max(right, r.right)
      bottom = Math.max(bottom, r.bottom)
    }
    for (const pseudo of ['::before', '::after']) {
      let pcs
      try {
        pcs = getComputedStyle(el, pseudo)
      } catch {
        continue
      }
      if (!pcs || pcs.content === 'none' || pcs.content === 'normal') continue
      if (pcs.position !== 'absolute' || pcs.pointerEvents === 'none') continue
      const insetTop = parseFloat(pcs.top)
      const insetRight = parseFloat(pcs.right)
      const insetBottom = parseFloat(pcs.bottom)
      const insetLeft = parseFloat(pcs.left)
      if (
        Number.isNaN(insetTop) &&
        Number.isNaN(insetRight) &&
        Number.isNaN(insetBottom) &&
        Number.isNaN(insetLeft)
      ) {
        continue
      }
      union({
        left: Number.isNaN(insetLeft) ? base.left : base.left + insetLeft,
        top: Number.isNaN(insetTop) ? base.top : base.top + insetTop,
        right: Number.isNaN(insetRight) ? base.right : base.right - insetRight,
        bottom: Number.isNaN(insetBottom) ? base.bottom : base.bottom - insetBottom,
      })
    }
    if (el.matches('input, select, textarea')) {
      let label = el.closest('label')
      if (!label && el.id) {
        try {
          label = document.querySelector('label[for="' + CSS.escape(el.id) + '"]')
        } catch {}
      }
      if (label && visible(label)) {
        const lr = label.getBoundingClientRect()
        if (lr.width > 0 && lr.height > 0) union(lr)
      }
    }
    return { left, top, right, bottom, width: right - left, height: bottom - top }
  }
  const touchTargets = []
  if (window.innerWidth < 768) {
    for (const control of controls) {
      const r = effectiveTargetRect(control.el, control.rect)
      if (r.width < 24 - 0.01 || r.height < 24 - 0.01) {
        touchTargets.push({
          selector: control.selector,
          rect: roundRect(r),
          text: control.text,
          width: round(r.width),
          height: round(r.height),
          elementRect: roundRect(control.rect),
        })
      }
    }
  }

  // ---------------------------------------------------------------- 6a. focus-visible style probe
  const focusProbe = []
  const probeTargets = []
  const probeButton = document.createElement('button')
  probeButton.type = 'button'
  probeButton.textContent = 'probe'
  probeButton.setAttribute('data-ui-audit-probe', '')
  const probeLink = document.createElement('a')
  probeLink.href = '#ui-audit-probe'
  probeLink.textContent = 'probe'
  probeLink.setAttribute('data-ui-audit-probe', '')
  for (const el of [probeButton, probeLink]) {
    el.style.position = 'absolute'
    el.style.left = '-9999px'
    el.style.top = '0'
    document.body.appendChild(el)
  }
  probeTargets.push({ kind: 'button', el: probeButton })
  probeTargets.push({ kind: 'link', el: probeLink })
  const focusRules = []
  function walkRules(rules) {
    for (const rule of rules) {
      if (rule.cssRules && rule.selectorText === undefined) {
        if (rule.conditionText && typeof window.matchMedia === 'function') {
          try {
            if (!window.matchMedia(rule.conditionText).matches) continue
          } catch {}
        }
        walkRules(rule.cssRules)
        continue
      }
      if (rule.selectorText && /:focus-visible/.test(rule.selectorText)) {
        focusRules.push(rule)
      }
    }
  }
  for (const sheet of document.styleSheets) {
    let rules
    try {
      rules = sheet.cssRules
    } catch {
      continue
    }
    if (rules) walkRules(rules)
  }
  for (const probe of probeTargets) {
    let outlineValue = ''
    let shadowValue = ''
    let matchedAny = false
    for (const rule of focusRules) {
      for (const selector of rule.selectorText.split(',')) {
        const trimmed = selector.trim()
        if (!/:focus-visible/.test(trimmed)) continue
        const clean = trimmed.replace(/:focus-visible/g, '').trim()
        if (/>\s*$/.test(clean)) continue
        let matches = false
        if (clean === '' || clean === '*') {
          matches = true
        } else {
          try {
            matches = probe.el.matches(clean)
          } catch {
            matches = false
          }
        }
        if (!matches) continue
        matchedAny = true
        const outline =
          rule.style.getPropertyValue('outline') ||
          [rule.style.outlineWidth, rule.style.outlineStyle, rule.style.outlineColor]
            .filter(Boolean)
            .join(' ')
        if (outline) outlineValue = outline
        const shadow = rule.style.getPropertyValue('box-shadow')
        if (shadow) shadowValue = shadow
      }
    }
    const hasOutline =
      !!outlineValue &&
      !/^\s*none\b/i.test(outlineValue) &&
      !/^\s*0(px)?(\s+none)?\s*$/i.test(outlineValue)
    const hasShadow = !!shadowValue && shadowValue.trim() !== 'none'
    if (!matchedAny || (!hasOutline && !hasShadow)) {
      focusProbe.push({
        target: probe.kind,
        selector: probe.kind === 'button' ? 'button:focus-visible' : 'a[href]:focus-visible',
        text: probe.kind === 'button' ? 'button' : 'link',
        rect: { x: 0, y: 0, width: 0, height: 0 },
        outline: outlineValue || null,
        boxShadow: shadowValue || null,
      })
    }
  }
  probeButton.remove()
  probeLink.remove()

  // ---------------------------------------------------------------- 7. schematic SVG geometry
  const schematics = []
  const svgVisible = (el) => {
    const cs = csOf(el)
    if (cs.display === 'none' || cs.visibility === 'hidden' || parseFloat(cs.opacity) <= 0.01) {
      return false
    }
    const r = rectOf(el)
    return r.width > 0 && r.height > 0
  }
  const boxOf = (el) => {
    const r = el.getBoundingClientRect()
    return {
      left: r.left,
      top: r.top,
      right: r.right,
      bottom: r.bottom,
      width: r.width,
      height: r.height,
    }
  }
  const schematicSvgs = [...document.querySelectorAll('svg')].filter(
    (svg) =>
      svg.querySelector('.elig-node, .criteria-stage') &&
      svgVisible(svg) &&
      !occluded(svg),
  )
  for (const svg of schematicSvgs) {
    const stageEls = [...svg.querySelectorAll('.criteria-stage, .elig-stage')]
    const fillIssues = []
    const textIssues = []
    const stageRects = []
    for (const stage of stageEls) {
      const rect = stage.querySelector('.elig-node rect, rect.elig-node')
      if (!rect) {
        fillIssues.push({
          missingRect: true,
          stage: stage.getAttribute('class') || '',
        })
        continue
      }
      const fill = getComputedStyle(rect).fill
      const transparent =
        fill === 'none' ||
        fill === 'transparent' ||
        /rgba\([^)]*,\s*0(?:\.0+)?\s*\)$/.test(fill)
      if (transparent) fillIssues.push({ fill, rect: rect.outerHTML.slice(0, 140) })
      const rb = boxOf(rect)
      stageRects.push({
        x: Number(rect.getAttribute('x')),
        y: Number(rect.getAttribute('y')),
        width: Number(rect.getAttribute('width')),
        height: Number(rect.getAttribute('height')),
      })
      for (const t of [...stage.querySelectorAll('text')]) {
        const tb = boxOf(t)
        const inside =
          tb.left >= rb.left - 1 &&
          tb.right <= rb.right + 1 &&
          tb.top >= rb.top - 1 &&
          tb.bottom <= rb.bottom + 1
        if (!inside) {
          textIssues.push({
            text: (t.textContent || '').trim().replace(/\s+/g, ' '),
            textBox: tb,
            rectBox: rb,
          })
        }
      }
    }
    const span = (key) => {
      if (stageRects.length === 0) return 0
      const values = stageRects.map((r) => r[key])
      return Math.max(...values) - Math.min(...values)
    }
    const orientation = span('x') >= span('y') ? 'row' : 'column'
    let alignment
    if (orientation === 'row') {
      alignment = {
        ok: span('y') <= 1 && span('height') <= 1,
        orientation,
        detail: `y span ${span('y').toFixed(1)}, height span ${span('height').toFixed(1)}`,
      }
    } else {
      alignment = {
        ok: span('x') <= 1 && span('width') <= 1,
        orientation,
        detail: `x span ${span('x').toFixed(1)}, width span ${span('width').toFixed(1)}`,
      }
    }
    const pathBoxes = [...svg.querySelectorAll('path, line')]
      .filter((el) => !el.closest('defs'))
      .map((el) => ({
        d: el.getAttribute('d') || '',
        cls: el.getAttribute('class') || '',
        box: boxOf(el),
      }))
      .filter((p) => p.box.width > 0 || p.box.height > 0)
    const textBoxes = [...svg.querySelectorAll('text')]
      .map((t) => ({
        text: (t.textContent || '').trim().replace(/\s+/g, ' '),
        box: boxOf(t),
      }))
      .filter((t) => t.text !== '' && (t.box.width > 0 || t.box.height > 0))
    const intersections = []
    for (const p of pathBoxes) {
      for (const t of textBoxes) {
        const overlapX = p.box.left < t.box.right - 1 && p.box.right > t.box.left + 1
        const overlapY = p.box.top < t.box.bottom - 1 && p.box.bottom > t.box.top + 1
        if (overlapX && overlapY) {
          intersections.push({ path: p.d.slice(0, 70), cls: p.cls, text: t.text })
        }
      }
    }
    const svgClass = svg.getAttribute('class') || 'svg'
    schematics.push({
      svgClass,
      stageCount: stageEls.length,
      fillIssues,
      textIssues,
      alignment,
      intersections,
    })
  }

  // ---------------------------------------------------------------- 8. content integrity
  const content = {
    brokenImages: [],
    unnamed: [],
    duplicateIds: [],
    brokenAriaRefs: [],
  }
  for (const img of document.images) {
    if (!img.getAttribute('src') && !img.getAttribute('srcset')) continue
    if (img.naturalWidth === 0) {
      content.brokenImages.push({
        selector: cssPath(img),
        rect: rectObj(rectOf(img)),
        text: img.getAttribute('alt') || img.src.slice(0, 80),
      })
    }
  }
  const accessibleName = (el) => {
    const ariaLabel = norm(el.getAttribute('aria-label'))
    if (ariaLabel) return ariaLabel
    const labelledby = norm(el.getAttribute('aria-labelledby'))
    if (labelledby) {
      const text = labelledby
        .split(/\s+/)
        .map((id) => document.getElementById(id)?.textContent || '')
        .join(' ')
      if (norm(text)) return norm(text)
    }
    const title = norm(el.getAttribute('title'))
    if (title) return title
    const text = norm(el.textContent)
    if (text) return text
    const imgAlt = el.querySelector('img[alt]')?.getAttribute('alt')
    if (norm(imgAlt)) return norm(imgAlt)
    const svgTitle = el.querySelector('svg title')?.textContent
    if (norm(svgTitle)) return norm(svgTitle)
    return ''
  }
  for (const el of document.querySelectorAll('button, a[href], [role="button"]')) {
    if (!visible(el)) continue
    const name = accessibleName(el)
    if (!name) {
      content.unnamed.push({
        selector: cssPath(el),
        rect: rectObj(rectOf(el)),
        text: norm(el.textContent).slice(0, 60),
      })
    }
  }
  const idMap = new Map()
  for (const el of document.querySelectorAll('[id]')) {
    const id = el.id
    if (!id) continue
    if (!idMap.has(id)) idMap.set(id, [])
    idMap.get(id).push(el)
  }
  for (const [id, list] of idMap) {
    if (list.length > 1) {
      content.duplicateIds.push({
        id,
        count: list.length,
        selectors: list.slice(0, 4).map((el) => cssPath(el)),
      })
    }
  }
  for (const el of document.querySelectorAll('[aria-labelledby], [aria-describedby], [aria-controls]')) {
    for (const attr of ['aria-labelledby', 'aria-describedby', 'aria-controls']) {
      const value = el.getAttribute(attr)
      if (!value) continue
      for (const id of value.split(/\s+/).filter(Boolean)) {
        if (!document.getElementById(id)) {
          content.brokenAriaRefs.push({
            selector: cssPath(el),
            attribute: attr,
            missingId: id,
            text: norm(el.textContent).slice(0, 60),
          })
        }
      }
    }
  }

  return {
    overflow,
    clipping,
    outOfViewport,
    textOverlaps,
    controlOverlaps,
    touchTargets,
    focusProbe,
    schematics,
    content,
  }
}

function auditResultsToFailures(result, context) {
  currentContext = context
  if (result.overflow.overflow) {
    addFailure('overflow', `documentElement.scrollWidth ${result.overflow.scrollWidth} > clientWidth ${result.overflow.clientWidth}`, {
      selector: 'html',
      rect: {
        x: 0,
        y: 0,
        width: result.overflow.scrollWidth,
        height: result.overflow.bodyScrollWidth,
      },
      text: result.overflow.text,
      extra: {
        scrollWidth: result.overflow.scrollWidth,
        clientWidth: result.overflow.clientWidth,
        bodyScrollWidth: result.overflow.bodyScrollWidth,
        bodyClientWidth: result.overflow.bodyClientWidth,
      },
    })
  }
  for (const item of result.clipping) {
    addFailure('text-clip', `text clipped (${item.axis}: scroll ${item.axis === 'x' ? `${item.scrollWidth}>${item.clientWidth}` : `${item.scrollHeight}>${item.clientHeight}`})`, {
      selector: item.selector,
      rect: item.rect,
      text: item.text,
      extra: item,
    })
  }
  for (const item of result.outOfViewport) {
    addFailure(
      'out-of-viewport',
      `element extends past viewport (left +${item.overflowLeft}, right +${item.overflowRight})`,
      {
        selector: item.selector,
        rect: item.rect,
        text: item.text,
        extra: { overflowLeft: item.overflowLeft, overflowRight: item.overflowRight },
      },
    )
  }
  for (const item of result.textOverlaps) {
    addFailure('overlap', `text overlaps text: ${item.a} <> ${item.b} (${JSON.stringify(item.textA)} / ${JSON.stringify(item.textB)})`, {
      selector: `${item.a} <> ${item.b}`,
      rect: item.rect,
      text: `${item.textA} | ${item.textB}`,
      extra: item,
    })
  }
  for (const item of result.controlOverlaps) {
    addFailure('overlap', `controls overlap: ${item.a} <> ${item.b} (${JSON.stringify(item.textA)} / ${JSON.stringify(item.textB)})`, {
      selector: `${item.a} <> ${item.b}`,
      rect: item.rect,
      text: `${item.textA} | ${item.textB}`,
      extra: item,
    })
  }
  for (const item of result.touchTargets) {
    addFailure('touch-target', `target ${item.width}x${item.height} < 24x24 at width ${context.width}`, {
      selector: item.selector,
      rect: item.rect,
      text: item.text,
      extra: item,
    })
  }
  for (const item of result.focusProbe) {
    addFailure('focus-ring', `no :focus-visible outline/box-shadow for ${item.target} (outline=${item.outline}, shadow=${item.boxShadow})`, {
      selector: item.selector,
      rect: item.rect,
      text: item.text,
      extra: item,
    })
  }
  for (const svg of result.schematics) {
    const variantMatch = svg.svgClass.match(/(?:criteria|eligibility)--(?:wide|narrow)/)
    const variant = variantMatch ? variantMatch[0] : svg.svgClass
    for (const issue of svg.fillIssues) {
      addFailure('svg', `${variant}: stage rect is not opaque: ${JSON.stringify(issue)}`, {
        selector: `svg.${svg.svgClass}`,
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: variant,
        extra: issue,
      })
    }
    for (const issue of svg.textIssues) {
      addFailure('svg', `${variant}: stage text "${issue.text}" escapes its box`, {
        selector: `svg.${svg.svgClass} text`,
        rect: issue.textBox,
        text: issue.text,
        extra: issue,
      })
    }
    if (!svg.alignment.ok) {
      addFailure('svg', `${variant}: stages not aligned (${svg.alignment.detail})`, {
        selector: `svg.${svg.svgClass}`,
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: variant,
        extra: svg.alignment,
      })
    }
    for (const issue of svg.intersections) {
      addFailure('svg', `${variant}: connector path intersects text "${issue.text}"`, {
        selector: `svg.${svg.svgClass} path`,
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: `${issue.text} / ${issue.cls}`,
        extra: issue,
      })
    }
  }
  for (const item of result.content.brokenImages) {
    addFailure('content', `image failed to load (naturalWidth 0): ${item.text}`, {
      selector: item.selector,
      rect: item.rect,
      text: item.text,
      extra: item,
    })
  }
  for (const item of result.content.unnamed) {
    addFailure('content', 'interactive element has empty accessible name', {
      selector: item.selector,
      rect: item.rect,
      text: item.text,
      extra: item,
    })
  }
  for (const item of result.content.duplicateIds) {
    addFailure('content', `duplicate id #${item.id} (${item.count} elements)`, {
      selector: item.selectors.join(', '),
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: item.id,
      extra: item,
    })
  }
  for (const item of result.content.brokenAriaRefs) {
    addFailure('content', `${item.attribute} points to missing id "${item.missingId}"`, {
      selector: item.selector,
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: item.text,
      extra: item,
    })
  }
  return (
    result.clipping.length +
    result.outOfViewport.length +
    result.textOverlaps.length +
    result.controlOverlaps.length +
    result.touchTargets.length +
    result.focusProbe.length +
    result.schematics.reduce(
      (sum, s) =>
        sum +
        s.fillIssues.length +
        s.textIssues.length +
        (s.alignment.ok ? 0 : 1) +
        s.intersections.length,
      0,
    ) +
    result.content.brokenImages.length +
    result.content.unnamed.length +
    result.content.duplicateIds.length +
    result.content.brokenAriaRefs.length +
    (result.overflow.overflow ? 1 : 0)
  )
}

async function runAxe(context) {
  currentContext = context
  const raw = await evaluate(
    `(typeof axe === 'undefined') ? '[]' : axe.run(document, { resultTypes: ['violations'] }).then((r) => JSON.stringify(r.violations.map((v) => ({
      id: v.id,
      impact: v.impact,
      help: v.help,
      nodes: v.nodes.slice(0, 5).map((n) => ({ target: n.target, html: (n.html || '').slice(0, 140), failureSummary: (n.failureSummary || '').slice(0, 200) })),
    }))))`,
    true,
  )
  const violations = JSON.parse(raw || '[]')
  for (const violation of violations) {
    for (const node of violation.nodes) {
      const target = Array.isArray(node.target) ? node.target.join(' ') : String(node.target)
      addFailure('axe', `axe ${violation.id} (${violation.impact}): ${violation.help}`, {
        selector: target,
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: node.html,
        extra: { id: violation.id, impact: violation.impact, failureSummary: node.failureSummary },
      })
    }
  }
  return violations.length
}

async function checkRuntime(context) {
  currentContext = context
  const pageEvents = await evaluate(
    `({ csp: (window.__uiAudit && window.__uiAudit.csp) || [], rejections: (window.__uiAudit && window.__uiAudit.rejections) || [] })`,
  ).catch(() => ({ csp: [], rejections: [] }))
  const allCsp = [...new Set([...(capture.csp || []), ...(pageEvents.csp || [])])]
  const allExceptions = [
    ...new Set([...(capture.exceptions || []), ...(pageEvents.rejections || [])]),
  ]
  let count = 0
  for (const text of capture.console) {
    addFailure('runtime', `console: ${text}`, {
      selector: 'window.console',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: text.slice(0, 100),
      extra: { kind: 'console' },
    })
    count += 1
  }
  for (const text of allExceptions) {
    addFailure('runtime', `exception: ${text}`, {
      selector: 'window',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: String(text).slice(0, 100),
      extra: { kind: 'exception' },
    })
    count += 1
  }
  for (const text of allCsp) {
    addFailure('runtime', `CSP violation: ${text}`, {
      selector: 'document',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: String(text).slice(0, 100),
      extra: { kind: 'csp' },
    })
    count += 1
  }
  for (const text of capture.network) {
    if (!apiAvailable && /\/api\//.test(text)) continue
    addFailure('runtime', `network: ${text}`, {
      selector: 'network',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: text.slice(0, 100),
      extra: { kind: 'network' },
    })
    count += 1
  }
  for (const text of capture.httpErrors) {
    if (!apiAvailable && /\/api\//.test(text)) continue
    addFailure('runtime', `network: ${text}`, {
      selector: 'network',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: text.slice(0, 100),
      extra: { kind: 'http' },
    })
    count += 1
  }
  return count
}

async function checkTabFocus(context) {
  currentContext = context
  await evaluate(
    `(() => { if (document.activeElement && document.activeElement.blur) document.activeElement.blur(); window.scrollTo(0, 0); return true; })()`,
  ).catch(() => {})
  await sleep(80)
  const seen = new Set()
  let count = 0
  for (let step = 0; step < 40; step += 1) {
    await send('Input.dispatchKeyEvent', {
      type: 'keyDown',
      key: 'Tab',
      code: 'Tab',
      windowsVirtualKeyCode: 9,
      nativeVirtualKeyCode: 9,
    })
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 })
    await sleep(25)
    const info = await evaluate(`(() => {
      const el = document.activeElement;
      if (!el || el === document.body || el === document.documentElement) return { stop: true };
      const r = el.getBoundingClientRect();
      const header = document.querySelector('.site-header');
      const hr = header ? header.getBoundingClientRect() : null;
      const cs = getComputedStyle(el);
      const inHeader = header ? header.contains(el) : false;
      let coveredByHeader = false;
      if (hr && !inHeader && r.top < hr.bottom - 1) {
        const x = Math.min(window.innerWidth - 1, Math.max(0, r.left + Math.min(r.width / 2, 24)));
        const y = Math.min(window.innerHeight - 1, Math.max(0, r.top + r.height / 2));
        const top = document.elementFromPoint(x, y);
        coveredByHeader = !!top && (top === header || header.contains(top));
      }
      const isSkip = !!(el.closest && el.closest('.skip-link'));
      let scrollAncestor = null;
      let ancestor = el.parentElement;
      while (ancestor && ancestor !== document.documentElement) {
        const acs = getComputedStyle(ancestor);
        if (
          (acs.overflowX === 'auto' || acs.overflowX === 'scroll') &&
          ancestor.scrollWidth > ancestor.clientWidth + 1
        ) {
          const ar = ancestor.getBoundingClientRect();
          scrollAncestor = {
            selector: ancestor.className || ancestor.tagName,
            scrollLeft: Math.round(ancestor.scrollLeft * 10) / 10,
            scrollWidth: ancestor.scrollWidth,
            clientWidth: ancestor.clientWidth,
            left: Math.round(ar.left * 10) / 10,
            right: Math.round(ar.right * 10) / 10,
          };
          break
        }
        ancestor = ancestor.parentElement;
      }
      const outlineStyle = cs.outlineStyle;
      const outlineWidth = parseFloat(cs.outlineWidth) || 0;
      const boxShadow = cs.boxShadow;
      const hasRing = (outlineStyle !== 'none' && outlineWidth > 0) || (boxShadow && boxShadow !== 'none');
      const id = el.id ? '#' + el.id : '';
      const cls = el.classList ? [...el.classList].slice(0, 2).map((c) => '.' + c).join('') : '';
      // Occluded/off-screen means "no positive intersection": a focused
      // scroll region can be taller than the viewport, and a control inside a
      // horizontal scroller can be partly clipped without becoming unusable.
      // The sticky-header check separately catches the case where the
      // focused part itself is hidden.
      const intersectsViewport =
        Math.min(r.bottom, window.innerHeight) - Math.max(r.top, 0) > 0 &&
        Math.min(r.right, window.innerWidth) - Math.max(r.left, 0) > 0;
      return {
        tag: el.tagName.toLowerCase(),
        selector: el.tagName.toLowerCase() + id + cls,
        text: (el.getAttribute('aria-label') || el.textContent || '').replace(/\\s+/g, ' ').trim().slice(0, 70),
        rect: { x: Math.round(r.left * 10) / 10, y: Math.round(r.top * 10) / 10, width: Math.round(r.width * 10) / 10, height: Math.round(r.height * 10) / 10 },
        left: r.left, right: r.right, top: r.top, bottom: r.bottom,
        insideViewport: intersectsViewport,
        coveredByHeader,
        inHeader,
        isSkip,
        scrollAncestor,
        headerBottom: hr ? Math.round(hr.bottom * 10) / 10 : 0,
        hasRing,
        outline: outlineStyle + ' ' + cs.outlineWidth,
        boxShadow,
      };
    })()`)
    if (!info || info.stop) break
    const key = info.selector + '|' + Math.round(info.rect.x) + ',' + Math.round(info.rect.y)
    if (seen.has(key)) continue
    seen.add(key)
    count += 1
    if (!info.insideViewport) {
      addFailure('focus', `tabbed element is outside viewport: ${info.selector} (${JSON.stringify(info.rect)})`, {
        selector: info.selector,
        rect: info.rect,
        text: info.text,
        extra: info,
      })
    }
    if (info.coveredByHeader && !info.inHeader) {
      addFailure('focus', `tabbed element is covered by sticky header (top ${info.rect.y} < header bottom ${info.headerBottom})`, {
        selector: info.selector,
        rect: info.rect,
        text: info.text,
        extra: info,
      })
    }
    if (!info.hasRing) {
      addFailure('focus-ring', `focused element has no visible ring (outline=${info.outline}, box-shadow=${info.boxShadow})`, {
        selector: info.selector,
        rect: info.rect,
        text: info.text,
        extra: info,
      })
    }
  }
  return count
}

// ------------------------------------------------------------------ matrix
const WIDTHS = [320, 390, 768, 1024, 1280, 1440]
const HEIGHTS = { 320: 640, 390: 844, 768: 900, 1024: 900, 1280: 1000, 1440: 1000 }
const THEMES = ['dark', 'light']
const SHOT_WIDTHS = new Set([390, 1280])

function stateList() {
  const apiWait = async (selector, ms = 15000) =>
    await waitUntil(async () => await evaluate(`!!document.querySelector(${JSON.stringify(selector)})`), ms, 150)
  const searchReady = async () => {
    const seen = await waitUntil(
      async () =>
        await evaluate(`(() => {
          // Skeleton rows also carry .result-card; wait for a real entry or
          // the empty state, never for the loading placeholder. While a new
          // query is in flight, keep the previous result set from satisfying
          // the probe.
          const submit = document.querySelector('.search-bar button[type="submit"]');
          const loading =
            !!document.querySelector('.results--skeleton') ||
            /searching/i.test(submit ? submit.textContent || '' : '');
          if (loading) return '';
          if (document.querySelector('.result-card:not(.result-card--skeleton)')) return 'results';
          if (document.querySelector('.results-empty')) return 'empty';
          const alert = document.querySelector('[role="alert"].error, .error[role="alert"], .match-state--error');
          if (alert) return 'error:' + (alert.textContent || '').replace(/\\s+/g, ' ').slice(0, 120);
          return '';
        })()`),
      15000,
      150,
    )
    return seen || ''
  }
  return [
    {
      slug: 'home',
      route: '/',
      state: 'home',
      setup: async () => null,
    },
    {
      slug: 'match',
      route: '/match',
      state: 'match',
      setup: async () => null,
    },
    {
      slug: 'about',
      route: '/about',
      state: 'about',
      setup: async () => null,
    },
    {
      slug: 'info',
      route: '/info',
      state: 'info',
      setup: async () => null,
    },
    {
      slug: 'glossary',
      route: '/glossary',
      state: 'glossary',
      setup: async () => null,
    },
    {
      slug: 'hover',
      route: '/',
      state: 'hover',
      motion: 'no-preference',
      setup: async () => {
        // The primary control on the search page is the submit button. It is
        // disabled while the field is empty, so type one character (below the
        // two-character debounce) to make it operable without starting a
        // search, then hover it. The header CTA/theme toggle are fallbacks for
        // any page where the field is absent.
        await evaluate(`(() => {
          const button = document.querySelector('.search-bar button[type="submit"]');
          if (button && button.disabled) {
            window.__uiAuditHelpers.setFieldByLabel('Search clinical trials', 'a');
          }
          return true;
        })()`)
        await sleep(80)
        const point = await evaluate(`(() => {
          const candidates = [
            ...document.querySelectorAll('.search-bar button[type="submit"]:not([disabled]), .cta-pill, main a.cta-secondary, .theme-toggle'),
          ];
          const shown = (el) => {
            const r = el.getBoundingClientRect();
            const cs = getComputedStyle(el);
            return r.width > 0 && r.height > 0 && cs.display !== 'none' &&
              cs.visibility !== 'hidden' && r.top >= 0 && r.bottom <= window.innerHeight &&
              r.left >= 0 && r.right <= window.innerWidth;
          };
          const target = candidates.find(shown);
          if (!target) return null;
          const r = target.getBoundingClientRect();
          return { x: r.left + r.width / 2, y: r.top + r.height / 2, selector: target.className || target.tagName };
        })()`)
        if (!point) return { fail: 'no visible primary control to hover' }
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: point.x, y: point.y })
        await sleep(450)
        return null
      },
    },
    {
      slug: 'search-results',
      route: '/search#q=diabetes',
      state: 'search-results',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen.startsWith('error:')) return { apiSkip: true, detail: seen }
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        return null
      },
    },
    {
      slug: 'saved-searches',
      route: '/search#q=diabetes',
      state: 'saved-searches',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen.startsWith('error:')) return { apiSkip: true, detail: seen }
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        // Open the disclosure first: the save button sits inside it, so it
        // is only reachable (and only "shown") once the panel is open.
        const opened = await evaluate(`(() => {
          const summary = document.querySelector('.saved-searches summary');
          if (!summary) return false;
          summary.scrollIntoView({ block: 'center' });
          summary.click();
          return true;
        })()`)
        if (!opened) return { fail: 'Saved searches summary not found' }
        const panelOpen = await waitUntil(
          async () => await evaluate(`!!document.querySelector('.saved-searches[open]')`),
          3000,
          100,
        )
        if (!panelOpen) return { fail: 'Saved searches panel did not open' }
        let saved = await evaluate(`window.__uiAuditHelpers.clickText('Save current search')`)
        if (!saved) {
          saved = await evaluate(`(() => {
            const button = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Save current search' && !b.disabled);
            if (!button) return false;
            button.click();
            return true;
          })()`)
        }
        if (!saved) return { fail: 'Save current search button not found or disabled' }
        const listed = await waitUntil(
          async () =>
            await evaluate(`(() => {
              const row = document.querySelector('.saved-searches__row');
              if (!row) return false;
              const buttons = [...row.querySelectorAll('button')].map((b) => b.textContent.trim());
              return buttons.includes('Restore') && buttons.includes('Delete');
            })()`),
          3000,
          100,
        )
        if (!listed) return { fail: 'saved search row with Restore and Delete did not appear' }
        await evaluate(`document.querySelector('.saved-searches')?.scrollIntoView({ block: 'start' })`)
        await sleep(150)
        return null
      },
    },
    {
      slug: 'search-compare',
      route: '/search#q=diabetes',
      state: 'search-compare',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen.startsWith('error:')) return { apiSkip: true, detail: seen }
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        const picked = await evaluate(`(() => {
          const boxes = [...document.querySelectorAll('input[type="checkbox"][aria-label^="Compare NCT"]')].filter((b) => !b.disabled);
          if (boxes.length < 2) return 0;
          boxes[0].scrollIntoView({ block: 'center' });
          boxes[0].click();
          boxes[1].click();
          return boxes.length;
        })()`)
        if (!picked || picked < 2) return { fail: 'fewer than two compare checkboxes on the results' }
        await evaluate(`document.querySelector('.compare-bar')?.scrollIntoView({ block: 'center' })`)
        await sleep(200)
        let opened = await evaluate(`window.__uiAuditHelpers.clickText('Compare trials')`)
        if (!opened) {
          opened = await evaluate(`(() => {
            const button = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Compare trials' && !b.disabled);
            if (!button) return false;
            button.click();
            return true;
          })()`)
        }
        if (!opened) return { fail: 'Compare trials button not found or disabled after two picks' }
        const open = await waitUntil(
          async () => await evaluate(`!!document.querySelector('.trial-compare')`),
          3000,
          100,
        )
        if (!open) return { fail: 'comparison table did not open' }
        await evaluate(`document.querySelector('.trial-compare')?.scrollIntoView({ block: 'start' })`)
        await sleep(150)
        return null
      },
    },
    {
      slug: 'search-geo',
      route: '/search#q=diabetes',
      state: 'search-geo',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen.startsWith('error:')) return { apiSkip: true, detail: seen }
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        // Open Advanced options, apply a proximity point (no radius: a
        // 25 km radius can legitimately narrow the query to no results),
        // and wait for the distances it adds to the result cards.
        const opened = await evaluate(`(() => {
          const summary = document.querySelector('.advanced-options summary');
          if (!summary) return false;
          summary.scrollIntoView({ block: 'center' });
          summary.click();
          return !!document.querySelector('.advanced-options[open]');
        })()`)
        if (!opened) return { fail: 'Advanced options panel did not open' }
        const filled = await evaluate(`(() => {
          const setField = (id, value) => {
            const el = document.getElementById(id);
            if (!el) return false;
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
            el.dispatchEvent(new Event('input', { bubbles: true }));
            return true;
          };
          return setField('nearby-latitude', '51.05') && setField('nearby-longitude', '3.71667');
        })()`)
        if (!filled) return { fail: 'Nearby latitude/longitude fields not found' }
        await sleep(120)
        let applied = await evaluate(`window.__uiAuditHelpers.clickText('Apply nearby')`)
        if (!applied) {
          applied = await evaluate(`(() => {
            const button = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Apply nearby' && !b.disabled);
            if (!button) return false;
            button.click();
            return true;
          })()`)
        }
        if (!applied) return { fail: 'Apply nearby button not found or disabled' }
        const shown = await waitUntil(
          async () => await evaluate(`/km away/i.test(document.body.innerText)`),
          4000,
          100,
        )
        if (!shown) return { fail: 'no distance label appeared after applying the nearby point' }
        await evaluate(`document.querySelector('.result-card')?.scrollIntoView({ block: 'start' })`)
        await sleep(150)
        return null
      },
    },
    {
      slug: 'search-noresults',
      route: '/search#q=zzzqxjv',
      state: 'search-noresults',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen.startsWith('error:')) return { apiSkip: true, detail: seen }
        if (seen !== 'empty') return { apiSkip: true, detail: `no-results view did not appear (${seen || 'timeout'})` }
        return null
      },
    },
    {
      slug: 'trial-sheet',
      route: '/search#q=diabetes',
      state: 'trial-sheet',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        const clicked = await evaluate(`window.__uiAuditHelpers.clickText('View trial brief')`)
        if (!clicked) return { fail: 'View trial brief button not found' }
        const ok = await waitUntil(
          async () =>
            await evaluate(`(() => {
              const dialog = document.querySelector('[role="dialog"]');
              const error = document.querySelector('.trial-error, .trial-state[role="alert"]');
              if (error) return 'error:' + (error.textContent || '').replace(/\\s+/g, ' ').slice(0, 100);
              if (!dialog) return '';
              if (dialog.getAttribute('aria-busy') === 'true') return '';
              if (dialog.querySelector('.eligibility-text .term-link')) return 'ready';
              if (dialog.querySelector('.trial-sheet__title') && !dialog.querySelector('.modal-status')) return 'ready';
              return '';
            })()`),
          15000,
          150,
        )
        if (String(ok || '').startsWith('error:')) return { apiSkip: true, detail: ok }
        if (ok !== 'ready') return { apiSkip: true, detail: `trial sheet did not finish loading (${ok || 'timeout'})` }
        // Publications panel: tolerate either linked-record links or the
        // empty-state NCT search links (the opened trial is data-dependent),
        // but any link present must be opener-safe and to PubMed/Europe PMC.
        // Links are inspected only, never followed.
        const evidence = await evaluate(`(() => {
          const section = document.querySelector('[aria-labelledby="trial-evidence-heading"]');
          if (!section) return null;
          return [...section.querySelectorAll('a[href]')].map((a) => ({
            href: a.getAttribute('href'),
            target: a.getAttribute('target'),
            rel: a.getAttribute('rel') ?? '',
          }));
        })()`)
        if (Array.isArray(evidence)) {
          const unsafe = evidence.filter((link) => {
            const relTokens = String(link.rel ?? '').split(/\s+/)
            const href = String(link.href ?? '')
            const safeHost = href.startsWith('https://pubmed.ncbi.nlm.nih.gov/') || href.startsWith('https://europepmc.org/')
            return link.target !== '_blank' || !(relTokens.includes('noopener') || relTokens.includes('noreferrer')) || !safeHost
          })
          if (unsafe.length > 0) return { fail: `publications panel has unsafe external links: ${JSON.stringify(unsafe).slice(0, 200)}` }
        }
        return null
      },
    },
    {
      slug: 'reference-panel',
      route: '/search#q=diabetes',
      state: 'reference-panel',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        const clicked = await evaluate(`window.__uiAuditHelpers.clickText('View trial brief')`)
        if (!clicked) return { fail: 'View trial brief button not found' }
        const ready = await waitUntil(
          async () =>
            await evaluate(`(() => {
              const dialog = document.querySelector('[role="dialog"]');
              const error = document.querySelector('.trial-error, .trial-state[role="alert"]');
              if (error) return 'error:' + (error.textContent || '').replace(/\\s+/g, ' ').slice(0, 100);
              if (!dialog || dialog.getAttribute('aria-busy') === 'true') return '';
              return dialog.querySelector('.eligibility-text .term-link') ? 'ready' : '';
            })()`),
          15000,
          150,
        )
        if (String(ready || '').startsWith('error:')) return { apiSkip: true, detail: ready }
        if (ready !== 'ready') return { apiSkip: true, detail: `trial sheet did not finish loading (${ready || 'timeout'})` }
        const opened = await evaluate(`(() => {
          const term = document.querySelector('.eligibility-text .term-link');
          if (!term) return false;
          term.click();
          return true;
        })()`)
        if (!opened) return { fail: 'raw-text term link not found' }
        const panel = await waitUntil(
          async () => await evaluate(`!!document.querySelector('#reference-panel')`),
          3000,
          100,
        )
        if (!panel) return { fail: 'reference panel did not open' }
        await sleep(150)
        return null
      },
    },
    {
      slug: 'ranking-detail',
      route: '/search#q=diabetes',
      state: 'ranking-detail',
      needsApi: true,
      setup: async () => {
        const seen = await searchReady()
        if (seen !== 'results') return { apiSkip: true, detail: `search results did not appear (${seen || 'timeout'})` }
        const clicked = await evaluate(`window.__uiAuditHelpers.clickText('Ranking detail')`)
        if (!clicked) return { fail: 'Ranking detail button not found' }
        const open = await waitUntil(
          async () =>
            await evaluate(`!!document.querySelector('.ranking-explanation__panel, .ranking-explanation [aria-expanded="true"]')`),
          3000,
          100,
        )
        if (!open) return { fail: 'ranking detail did not open' }
        await sleep(120)
        return null
      },
    },
    {
      slug: 'filter-rail',
      route: '/',
      state: 'filter-rail',
      applicable: (width) => width < 1024,
      setup: async () => {
        const clicked = await evaluate(`(() => {
          const toggle = document.querySelector('.filter-rail__toggle');
          if (!toggle) return false;
          const r = toggle.getBoundingClientRect();
          if (r.width === 0 || r.height === 0) return false;
          toggle.click();
          return true;
        })()`)
        if (!clicked) return { fail: 'filter rail toggle not visible/found' }
        const open = await waitUntil(
          async () =>
            await evaluate(`(() => {
              const rail = document.querySelector('.filter-rail');
              const body = document.querySelector('#filter-rail-body, .filter-rail__body');
              if (!rail || rail.getAttribute('data-open') !== 'true') return false;
              if (!body) return false;
              const cs = getComputedStyle(body);
              return cs.display !== 'none';
            })()`),
          3000,
          100,
        )
        if (!open) return { fail: 'filter rail did not open' }
        await sleep(120)
        return null
      },
    },
    {
      slug: 'match-error',
      route: '/match',
      state: 'match-error',
      setup: async () => {
        // Wait for the hydrated form, not just the prerendered shell: clicking
        // before React's handlers attach leaves the DOM unchanged.
        const formReady = await waitUntil(
          async () =>
            await evaluate(`(() => {
              const form = document.querySelector('form.match-form');
              if (!form) return false;
              const age = document.querySelector('form.match-form input[id$="-age"]');
              return !!age && !age.disabled;
            })()`),
          6000,
          100,
        )
        if (!formReady) return { fail: 'match form did not become ready' }
        const set = await evaluate(
          `window.__uiAuditHelpers.setFieldByLabel('Age (years)', '500')`,
        )
        if (!set) return { fail: 'age field not found' }
        await waitUntil(
          async () =>
            await evaluate(`(() => {
              const age = document.querySelector('form.match-form input[id$="-age"]');
              return !!age && age.value === '500';
            })()`),
          2000,
          50,
        )
        await sleep(120)
        const clickSubmit = () =>
          evaluate(`(() => {
            const form = document.querySelector('form.match-form');
            if (!form) return false;
            const submit = [...form.querySelectorAll('button[type="submit"]')].find(
              (button) => (button.textContent || '').trim() === 'Match trials',
            );
            if (!submit || submit.disabled) return false;
            submit.scrollIntoView({ block: 'center' });
            submit.focus();
            submit.click();
            return true;
          })()`)
        let clicked = await clickSubmit()
        if (!clicked) return { fail: 'Match trials submit button not found in form' }
        const readAlert = async () =>
          await evaluate(`(() => {
            const alert = document.querySelector('form .error[role="alert"], [role="alert"]');
            return alert ? (alert.textContent || '').replace(/\\s+/g, ' ').slice(0, 120) : '';
          })()`)
        let alert = await waitUntil(readAlert, 1200, 100)
        if (!alert) {
          // One retry covers hydration arriving a beat after the first click.
          await clickSubmit()
          alert = await waitUntil(readAlert, 2500, 100)
        }
        if (!alert) return { fail: 'validation error did not appear' }
        const readState = () =>
          evaluate(`(() => {
            const alert = document.querySelector('form .error[role="alert"], [role="alert"]');
            if (!alert) return null;
            const rect = alert.getBoundingClientRect();
            const cs = getComputedStyle(alert);
            const active = document.activeElement;
            return {
              visible:
                cs.display !== 'none' &&
                cs.visibility !== 'hidden' &&
                parseFloat(cs.opacity) > 0 &&
                rect.width * rect.height > 0 &&
                rect.bottom > 0 &&
                rect.top < window.innerHeight &&
                rect.right > 0 &&
                rect.left < window.innerWidth,
              focused: !!active && (active === alert || alert.contains(active)),
              rect: { top: rect.top, bottom: rect.bottom, height: rect.height },
              scrollY: window.scrollY,
              active: active ? active.tagName : null,
            };
          })()`)
        const state = await waitUntil(async () => {
          const current = await readState()
          return current && current.visible && current.focused ? current : null
        }, 1500, 100)
        if (!state) {
          const last = await readState()
          const reasons = []
          if (!last || !last.visible) reasons.push('not visible in viewport')
          if (!last || !last.focused) reasons.push('did not receive focus')
          return {
            fail: `validation alert was rendered but ${reasons.join(' and ') || 'not revealed'} (${JSON.stringify(last)})`,
          }
        }
        // Return to the top for the geometry checks; the focus/visibility
        // guard above is what this state exists to verify.
        await evaluate(`window.scrollTo(0, 0)`)
        await sleep(80)
        return null
      },
    },
    {
      slug: 'match-results',
      route: '/match',
      state: 'match-results',
      needsApi: true,
      setup: async () => {
        if (!apiAvailable) return { apiSkip: true, detail: 'API unreachable' }
        const a = await evaluate(`window.__uiAuditHelpers.setFieldByLabel('Age (years)', '50')`)
        const b = await evaluate(`window.__uiAuditHelpers.setFieldByLabel('Sex', 'female')`)
        const c = await evaluate(`window.__uiAuditHelpers.setFieldByLabel('Pregnant', 'no')`)
        // A match needs free text: at least one condition, medication or
        // note. Without this the structured-only profile is refused (400)
        // and every match-results run skips as "API unavailable".
        const d = await evaluate(`window.__uiAuditHelpers.setFieldByLabel('Conditions', 'breast cancer')`)
        if (!a || !b || !c || !d) return { fail: 'match form fields not found' }
        await sleep(120)
        const clicked = await evaluate(`window.__uiAuditHelpers.clickText('Match trials')`)
        if (!clicked) return { fail: 'Match trials button not found' }
        const outcome = await waitUntil(
          async () =>
            await evaluate(`(() => {
              if (document.querySelector('.verdict-panel')) return 'results';
              const failed = document.querySelector('.match-state--error, [role="alert"].error, .match-form .error[role="alert"]');
              if (failed) return 'error:' + (failed.textContent || '').replace(/\\s+/g, ' ').slice(0, 120);
              return '';
            })()`),
          25000,
          200,
        )
        if (String(outcome || '').startsWith('error:')) return { apiSkip: true, detail: outcome }
        if (outcome !== 'results') return { apiSkip: true, detail: `match results did not appear (${outcome || 'timeout'})` }
        return null
      },
    },
  ]
}

const API_STATE_WIDTHS = new Set([390, 1280])

async function runOneState(stateInfo, width, height, theme) {
  const context = {
    route: stateInfo.route,
    state: stateInfo.slug,
    width,
    height,
    theme,
  }
  currentContext = context
  if (stateInfo.applicable && !stateInfo.applicable(width)) return
  if (stateInfo.needsApi && !apiAvailable) {
    skipped.push({ ...context, reason: 'API unavailable' })
    console.log(`skip [${stateInfo.slug} ${stateInfo.route} ${width}/${theme}] API unavailable`)
    return
  }
  if (stateInfo.needsApi && !API_STATE_WIDTHS.has(width)) {
    // API-backed interaction states run at the two representative widths;
    // the pure-layout matrix still covers every width. This keeps the
    // production rate limiter out of the result and halves the runtime.
    skipped.push({
      ...context,
      reason: 'API-dependent state limited to 390/1280 to respect API rate limits',
    })
    console.log(`skip [${stateInfo.slug} ${stateInfo.route} ${width}/${theme}] API-dependent state limited to 390/1280`)
    return
  }
  const beforeFailures = failures.length
  try {
    // Begin capture before navigation so load-time console/CSP/network errors
    // are part of this state, not silently discarded with the previous page.
    capture = freshCapture()
    requestUrls.clear()
    await goto(stateInfo.route, {
      width,
      height,
      theme,
      motion: stateInfo.motion || 'reduce',
    })
    await waitForReady()
    // A reload restores the previous scroll offset. Each state is audited from
    // the top of the page so sticky chrome is compared with the layout a reader
    // first sees, not with content scrolled underneath it.
    await evaluate(`window.scrollTo(0, 0)`).catch(() => {})
    await sleep(60)
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 0, y: 0 }).catch(() => {})
    const setupResult = await stateInfo.setup()
    if (setupResult && setupResult.apiSkip) {
      const rateLimited = [...capture.httpErrors, ...capture.network].some((entry) =>
        /429|too many requests|rate[ -]?limit/i.test(entry),
      )
      const reason = rateLimited ? 'API rate-limited' : 'API unavailable'
      skipped.push({ ...context, reason: `${reason}: ${setupResult.detail}` })
      console.log(`skip [${stateInfo.slug} ${stateInfo.route} ${width}/${theme}] ${reason} (${setupResult.detail})`)
      return
    }
    if (setupResult && setupResult.fail) {
      addFailure('state-setup', setupResult.fail, {
        selector: stateInfo.route,
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: stateInfo.slug,
      })
    }
    // Interactions such as scrolling a validation alert into view leave the
    // page scrolled. Geometry checks below assume the top-of-page layout even
    // when setup failed, so reset it unconditionally.
    await evaluate(`window.scrollTo(0, 0)`).catch(() => {})
    await waitForReady()
    await sleep(120)
    const auditResult = await evaluate(`(${auditInPage.toString()})()`)
    auditResultsToFailures(auditResult, context)
    await runAxe(context)
    await checkRuntime(context)
    if (!noShots && SHOT_WIDTHS.has(width)) {
      await screenshot(`ui-${stateInfo.slug}-${width}-${theme}`)
    }
    await checkTabFocus(context)
    statesRun.push(context)
    const stateFailures = failures.length - beforeFailures
    if (stateFailures === 0) {
      console.log(`ok   [${stateInfo.slug} ${stateInfo.route} ${width}/${theme}]`)
    } else {
      console.log(`     [${stateInfo.slug} ${stateInfo.route} ${width}/${theme}] ${stateFailures} failure(s)`)
    }
  } catch (error) {
    addFailure('audit-error', `audit crashed: ${String(error && error.message ? error.message : error)}`, {
      selector: stateInfo.route,
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: stateInfo.slug,
    })
  }
}

async function auditThemeToggle() {
  const context = {
    route: '/',
    state: 'theme-toggle',
    width: 1280,
    height: 1000,
    theme: 'dark',
  }
  currentContext = context
  try {
    await goto('/', { width: 1280, height: 1000, theme: 'dark' })
    await waitForReady()
    const before = await evaluate(`({ theme: document.documentElement.dataset.theme || null, stored: localStorage.getItem('trialscope-theme') })`)
    if (before.theme !== 'dark') {
      addFailure('theme-toggle', `expected initial dark theme from prefers-color-scheme, got ${before.theme}`, {
        selector: 'html',
        rect: { x: 0, y: 0, width: 1280, height: 1000 },
        text: String(before.theme),
      })
    }
    const clicked = await evaluate(`(() => {
      const toggle = document.querySelector('.theme-toggle');
      if (!toggle) return false;
      toggle.click();
      return true;
    })()`)
    if (!clicked) {
      addFailure('theme-toggle', 'theme toggle button not found', {
        selector: '.theme-toggle',
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: '',
      })
      return
    }
    await sleep(250)
    const after = await evaluate(`({ theme: document.documentElement.dataset.theme || null, stored: localStorage.getItem('trialscope-theme') })`)
    if (after.theme !== 'light') {
      addFailure('theme-toggle', `toggle did not switch to light (data-theme=${after.theme})`, {
        selector: 'html',
        rect: { x: 0, y: 0, width: 1280, height: 1000 },
        text: String(after.theme),
      })
    }
    if (after.stored !== 'light') {
      addFailure('theme-toggle', `toggle did not persist palette (localStorage=${after.stored})`, {
        selector: '.theme-toggle',
        rect: { x: 0, y: 0, width: 0, height: 0 },
        text: String(after.stored),
      })
    }
    const beforeLoad = loadCount
    await send('Page.reload', { ignoreCache: true })
    await waitUntil(async () => loadCount > beforeLoad, 10000, 30)
    await waitForReady()
    await evaluate(`window.scrollTo(0, 0)`).catch(() => {})
    const reloaded = await evaluate(`({ theme: document.documentElement.dataset.theme || null, stored: localStorage.getItem('trialscope-theme') })`)
    if (reloaded.theme !== 'light') {
      addFailure('theme-toggle', `persisted theme did not survive reload (data-theme=${reloaded.theme})`, {
        selector: 'html',
        rect: { x: 0, y: 0, width: 1280, height: 1000 },
        text: String(reloaded.theme),
      })
    }
    capture = freshCapture()
    requestUrls.clear()
    await evaluate(`(() => { if (window.__uiAudit) { window.__uiAudit.csp = []; window.__uiAudit.rejections = []; } return true; })()`).catch(() => {})
    const auditResult = await evaluate(`(${auditInPage.toString()})()`)
    auditResultsToFailures(auditResult, context)
    await runAxe(context)
    await checkRuntime(context)
    if (!noShots) await screenshot('ui-theme-toggle-1280-light')
    statesRun.push(context)
    console.log(`ok   [theme-toggle / 1280/light]`)
    await evaluate(`localStorage.removeItem('trialscope-theme')`).catch(() => {})
  } catch (error) {
    addFailure('audit-error', `theme toggle check crashed: ${String(error && error.message ? error.message : error)}`, {
      selector: 'html',
      rect: { x: 0, y: 0, width: 0, height: 0 },
      text: 'theme-toggle',
    })
  }
}

const wantedWidths = widthFilter
  ? widthFilter.split(',').map((value) => Number(value.trim())).filter((value) => Number.isFinite(value))
  : WIDTHS
const wantedThemes = themeFilter
  ? themeFilter.split(',').map((value) => value.trim()).filter(Boolean)
  : THEMES
const states = stateList().filter((item) => !onlyFilter || item.slug.includes(onlyFilter) || item.route.includes(onlyFilter))

try {
  for (const width of wantedWidths) {
    const height = HEIGHTS[width] ?? 1000
    for (const theme of wantedThemes) {
      for (const state of states) {
        await runOneState(state, width, height, theme)
      }
    }
  }
  if (!onlyFilter && !widthFilter && !themeFilter) {
    await auditThemeToggle()
  }
  const report = {
    generatedAt: new Date().toISOString(),
    base,
    apiOrigin,
    apiAvailable,
    widths: wantedWidths,
    themes: wantedThemes,
    checks: [
      'overflow',
      'text-clip',
      'out-of-viewport',
      'overlap',
      'touch-target',
      'focus-ring',
      'focus',
      'svg',
      'content',
      'runtime',
      'axe',
      'theme-toggle',
    ],
    statesRun,
    skipped,
    failureCount: failures.length,
    failures,
  }
  mkdirSync(join(root, 'qa-shots'), { recursive: true })
  writeFileSync(join(root, 'qa-shots', 'ui-report.json'), JSON.stringify(report, null, 2))
  if (failures.length > 0) {
    console.log('')
    printFailureGroups()
  }
  console.log(
    failures.length === 0
      ? `\nui audit: OK`
      : `\nui audit: ${failures.length} failure(s) across ${failureGroups.size} distinct cause(s)`,
  )
  if (skipped.length > 0) {
    console.log(`ui audit: ${skipped.length} API-dependent state(s) skipped`)
  }
  process.exitCode = failures.length === 0 ? 0 : 1
} finally {
  ws.close()
  chrome.kill()
  local?.server.close()
  try {
    rmSync(profile, { recursive: true, force: true })
  } catch {}
}
