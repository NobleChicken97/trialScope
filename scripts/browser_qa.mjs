#!/usr/bin/env node
/**
 * Browser QA for the deployed (or locally served) TrialScope UI.
 *
 * This is the repeatable check for the class of defects that jsdom unit tests
 * cannot see: horizontal overflow, clipped SVG labels, CSS that hides a
 * control, a contradictory form state, hover transforms, console/CSP errors,
 * and axe violations across routes, widths and themes.
 *
 * Usage:
 *   node scripts/browser_qa.mjs                     # audit production
 *   node scripts/browser_qa.mjs --base http://localhost:8099
 *   node scripts/browser_qa.mjs --dist web/dist     # serve a build, then audit it
 *
 * `--dist` starts a throwaway static server with the same routing the CDN
 * function provides (nested route shells, SPA fallback for other paths), so a
 * build can be audited before it is deployed.
 *
 * Requires Node 22+ (global WebSocket) and Chrome/Chromium. Set CHROME_PATH
 * when Chrome is not in a standard location. No npm dependencies.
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
const staticRoutes = JSON.parse(readFileSync(join(root, 'web', 'src', 'lib', 'staticRoutes.json'), 'utf8'))
const shells = new Set(
  (Array.isArray(staticRoutes) ? staticRoutes : staticRoutes.routes ?? Object.values(staticRoutes)).map(
    (route) => (typeof route === 'string' ? route : route.path ?? route.route),
  ),
)

/** Serves a built `dist` directory with the CDN function's routing rules. */
function serveDist(distDir) {
  const dist = resolve(root, distDir)
  if (!existsSync(join(dist, 'index.html'))) {
    console.error(`browser_qa: ${dist} has no index.html; run the build first`)
    process.exit(2)
  }
  // API calls are proxied to production, so the audit exercises real responses
  // instead of a local 404 that fails for the wrong reason.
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
    const server = createServer(async (request, response) => {
      const url = request.url ?? '/'
      if (url.startsWith('/api/')) {
        try {
          // The body must be forwarded byte for byte; without it every POST
          // arrives empty and the API answers 400 for a harness bug.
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
      response.writeHead(200, {
        'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
        'cache-control': 'no-store',
      })
      createReadStream(file).pipe(response)
    })
    server.listen(0, '127.0.0.1', () => {
      const { port: bound } = server.address()
      console.log(`browser_qa: serving ${dist} on http://127.0.0.1:${bound} (api -> ${apiOrigin})`)
      resolvePromise({ server, origin: `http://127.0.0.1:${bound}` })
    })
  })
}

const distArg = arg('--dist', '')
const local = distArg ? await serveDist(distArg) : null
const base = (arg('--base', local ? local.origin : 'https://trialscope.noblechicken.me')).replace(/\/+$/, '')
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
  console.error('browser_qa: no Chrome found; pass --chrome or set CHROME_PATH')
  process.exit(2)
}

const axeSource = readFileSync(join(root, 'web', 'node_modules', 'axe-core', 'axe.min.js'), 'utf8')
const profile = mkdtempSync(join(tmpdir(), 'trialscope-qa-'))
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
  console.error('browser_qa: Chrome debugging endpoint did not start')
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
const events = []
let consoleErrors = []
let apiCalls = []
ws.onmessage = (event) => {
  const message = JSON.parse(event.data)
  if (message.id) {
    const settle = pending.get(message.id)
    pending.delete(message.id)
    if (settle) settle(message)
  } else {
    events.push(message)
    if (message.method === 'Log.entryAdded' && message.params.entry.level === 'error') {
      consoleErrors.push(message.params.entry.text)
    }
    if (message.method === 'Runtime.exceptionThrown') {
      consoleErrors.push(message.params.exceptionDetails.text)
    }
    if (message.method === 'Network.responseReceived') {
      const { url, status } = message.params.response
      if (url.includes('/api/')) apiCalls.push(`${status} ${url.replace(/^https?:\/\/[^/]+/, '')}`)
    }
    if (message.method === 'Network.loadingFailed') {
      apiCalls.push(`FAILED ${message.params.errorText}`)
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
const evaluate = async (expression, awaitPromise = false) =>
  (
    await send('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise,
    })
  ).result.value

await send('Page.enable')
await send('Runtime.enable')
await send('Log.enable')
await send('Network.enable')
await send('Page.addScriptToEvaluateOnNewDocument', { source: axeSource })

const failures = []
function check(name, condition, detail = '') {
  if (condition) {
    console.log(`ok   ${name}`)
  } else {
    console.log(`FAIL ${name}${detail ? `: ${detail}` : ''}`)
    failures.push(name)
  }
}

async function navigate(path, { width = 1280, height = 1000, theme = 'dark', motion = 'reduce', wait = 2200 } = {}) {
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
  consoleErrors = []
  apiCalls = []
  events.length = 0
  const loaded = new Promise((resolvePromise) => {
    const started = Date.now()
    const timer = setInterval(() => {
      if (events.some((entry) => entry.method === 'Page.loadEventFired') || Date.now() - started > 10000) {
        clearInterval(timer)
        resolvePromise()
      }
    }, 50)
  })
  await send('Page.navigate', { url: base + path })
  await loaded
  await sleep(wait)
}

async function clickText(text) {
  return evaluate(`(() => {
    const b = [...document.querySelectorAll('button')].find((x) => x.textContent.trim().includes(${JSON.stringify(text)}));
    if (!b) return 'not-found';
    b.click();
    return 'clicked';
  })()`)
}

/** Clicks the first search result and waits for the trial sheet content. */
async function openTrialSheet() {
  for (let i = 0; i < 40; i += 1) {
    if ((await clickText('View trial brief')) === 'clicked') break
    await sleep(400)
  }
  for (let i = 0; i < 60; i += 1) {
    const ready = await evaluate(
      `!!document.querySelector('[role=dialog]') && !!document.querySelector('.eligibility-text .term-link')`,
    )
    if (ready) return true
    await sleep(250)
  }
  return false
}

/** Saves a viewport screenshot for human review and returns its path. */
async function screenshot(name) {
  const { data } = await send('Page.captureScreenshot', { format: 'png' })
  const dir = join(root, 'qa-shots')
  mkdirSync(dir, { recursive: true })
  const file = join(dir, `${name}.png`)
  writeFileSync(file, Buffer.from(data, 'base64'))
  console.log(`shot ${file}`)
  return file
}

async function auditPage(label) {
  const info = await evaluate(`JSON.stringify({
    overflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    h1s: [...document.querySelectorAll('h1')].map((h) => h.textContent.trim()),
    duplicateIds: (() => { const ids = [...document.querySelectorAll('[id]')].map((el) => el.id); return ids.filter((id, i) => ids.indexOf(id) !== i); })(),
    unnamed: [...document.querySelectorAll('button, a[href]')].filter((el) => {
      const name = (el.getAttribute('aria-label') || el.textContent || el.getAttribute('title') || '').trim();
      return name === '';
    }).length,
    nav: [...document.querySelectorAll('.site-nav a')].map((a) => a.textContent.trim()),
    textOverflow: [...document.querySelectorAll('body *')].filter((el) => {
      const cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) return false;
      if (el.classList.contains('visually-hidden')) return false;
      const ownsText = [...el.childNodes].some((node) => node.nodeType === 3 && node.textContent.trim() !== '');
      if (!ownsText) return false;
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) return false;
      return el.scrollWidth > el.clientWidth + 1;
    }).map((el) => {
      const classes = [...el.classList].map((c) => '.' + c).join('');
      return {
        selector: el.tagName.toLowerCase() + (el.id ? '#' + el.id : '') + classes,
        text: (el.textContent || '').trim().replace(/\\s+/g, ' ').slice(0, 80),
        scrollWidth: el.scrollWidth,
        clientWidth: el.clientWidth,
      };
    }).slice(0, 12),
  })`)
  const state = JSON.parse(info)
  check(`${label}: no horizontal overflow`, !state.overflow)
  check(`${label}: no visible text overflows its box`, state.textOverflow.length === 0, JSON.stringify(state.textOverflow))
  check(`${label}: exactly one h1`, state.h1s.length === 1, JSON.stringify(state.h1s))
  check(`${label}: no duplicate ids`, state.duplicateIds.length === 0, state.duplicateIds.join(','))
  check(`${label}: interactive elements have names`, state.unnamed === 0, String(state.unnamed))
  check(`${label}: no console/CSP errors`, consoleErrors.length === 0, JSON.stringify(consoleErrors.slice(0, 2)))
  const axe = JSON.parse(
    await evaluate(
      `axe.run(document, { resultTypes: ['violations'] }).then((r) => JSON.stringify(r.violations.map((v) => ({ id: v.id, impact: v.impact, nodes: v.nodes.length }))))`,
      true,
    ),
  )
  check(`${label}: axe 0 violations`, axe.length === 0, JSON.stringify(axe))
  return state
}

/** Geometric invariants for the rendered schematic drawings. */
async function auditSchematics(label) {
  const raw = await evaluate(`JSON.stringify((() => {
    const visible = (el) => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      return r.width > 0 && r.height > 0 && cs.display !== 'none' && cs.visibility !== 'hidden';
    };
    const box = (el) => {
      const r = el.getBoundingClientRect();
      return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height };
    };
    const svgs = [...document.querySelectorAll('svg')].filter((svg) =>
      svg.querySelector('.elig-node, .criteria-stage') && visible(svg),
    );
    return svgs.map((svg) => {
      const stages = [...svg.querySelectorAll('.criteria-stage, .elig-stage')];
      const fillIssues = [];
      const textIssues = [];
      const stageRects = [];
      for (const stage of stages) {
        const rect = stage.querySelector('.elig-node rect, rect.elig-node');
        if (!rect) {
          fillIssues.push({ missingRect: true, stage: stage.getAttribute('class') || '' });
          continue;
        }
        const fill = getComputedStyle(rect).fill;
        const transparent = fill === 'none' || fill === 'transparent' || /rgba\\([^)]*,\\s*0(?:\\.0+)?\\s*\\)$/.test(fill);
        if (transparent) fillIssues.push({ fill, rect: rect.outerHTML.slice(0, 140) });
        const rb = box(rect);
        stageRects.push({
          x: Number(rect.getAttribute('x')),
          y: Number(rect.getAttribute('y')),
          width: Number(rect.getAttribute('width')),
          height: Number(rect.getAttribute('height')),
        });
        for (const t of [...stage.querySelectorAll('text')]) {
          const tb = box(t);
          const inside = tb.left >= rb.left - 1 && tb.right <= rb.right + 1 && tb.top >= rb.top - 1 && tb.bottom <= rb.bottom + 1;
          if (!inside) {
            textIssues.push({
              text: (t.textContent || '').trim().replace(/\\s+/g, ' '),
              textBox: tb,
              rectBox: rb,
            });
          }
        }
      }
      const span = (key) => {
        if (stageRects.length === 0) return 0;
        const values = stageRects.map((r) => r[key]);
        return Math.max(...values) - Math.min(...values);
      };
      const orientation = span('x') >= span('y') ? 'row' : 'column';
      let alignment;
      if (orientation === 'row') {
        alignment = {
          ok: span('y') <= 1 && span('height') <= 1,
          orientation,
          detail: 'y span ' + span('y').toFixed(1) + ', height span ' + span('height').toFixed(1),
        };
      } else {
        alignment = {
          ok: span('x') <= 1 && span('width') <= 1,
          orientation,
          detail: 'x span ' + span('x').toFixed(1) + ', width span ' + span('width').toFixed(1),
        };
      }
      const pathBoxes = [...svg.querySelectorAll('path, line')]
        .filter((el) => !el.closest('defs'))
        .map((el) => ({ d: el.getAttribute('d') || '', cls: el.getAttribute('class') || '', box: box(el) }))
        .filter((p) => p.box.width > 0 || p.box.height > 0);
      const textBoxes = [...svg.querySelectorAll('text')]
        .map((t) => ({ text: (t.textContent || '').trim().replace(/\\s+/g, ' '), box: box(t) }))
        .filter((t) => t.text !== '' && (t.box.width > 0 || t.box.height > 0));
      const intersections = [];
      for (const p of pathBoxes) {
        for (const t of textBoxes) {
          const overlapX = p.box.left < t.box.right - 1 && p.box.right > t.box.left + 1;
          const overlapY = p.box.top < t.box.bottom - 1 && p.box.bottom > t.box.top + 1;
          if (overlapX && overlapY) {
            intersections.push({ path: p.d.slice(0, 70), cls: p.cls, text: t.text });
          }
        }
      }
      return {
        svgClass: svg.getAttribute('class') || 'svg',
        stageCount: stages.length,
        fillIssues,
        textIssues,
        alignment,
        intersections,
      };
    });
  })())`)
  const schematics = JSON.parse(raw)
  check(`${label}: schematic drawing found`, schematics.length > 0, String(schematics.length))
  for (const s of schematics) {
    const variantMatch = s.svgClass.match(/(?:criteria|eligibility)--(?:wide|narrow)/)
    const variant = variantMatch ? variantMatch[0] : s.svgClass
    const name = `${label} ${variant}`
    check(`${name}: every stage rect has an opaque fill`, s.fillIssues.length === 0, JSON.stringify(s.fillIssues.slice(0, 3)))
    check(`${name}: every stage text sits inside its box`, s.textIssues.length === 0, JSON.stringify(s.textIssues.slice(0, 4)))
    check(`${name}: stages aligned (${s.alignment.orientation})`, s.alignment.ok, s.alignment.detail)
    check(`${name}: no connector path intersects text`, s.intersections.length === 0, JSON.stringify(s.intersections.slice(0, 4)))
  }
}

try {
  // 1. Every route at phone and desktop widths, both themes.
  for (const width of [390, 1280]) {
    for (const theme of ['dark', 'light']) {
      const suffix = `${width}/${theme}`
      for (const path of ['/', '/match', '/about', '/info', '/glossary']) {
        await navigate(path, { width, height: width < 600 ? 844 : 1000, theme })
        await auditPage(`${path} ${suffix}`)
      }
    }
  }

  // 2. Search-first home at phone width: search field visible, filters collapsed.
  await navigate('/', { width: 390, height: 844, theme: 'dark', motion: 'no-preference' })
  const home = JSON.parse(
    await evaluate(`JSON.stringify({
      inputTop: document.querySelector('#trial-search')?.getBoundingClientRect().top ?? 9999,
      hasHero: !!document.querySelector('.hero'),
      hasStats: !!document.querySelector('.stats-panel'),
      toggle: document.querySelector('.filter-rail__toggle')?.getAttribute('aria-expanded') ?? null,
      bodyDisplay: document.querySelector('.filter-rail__body') ? getComputedStyle(document.querySelector('.filter-rail__body')).display : null,
    })`),
  )
  check('home: search field in first viewport', home.inputTop > 0 && home.inputTop < 844, String(home.inputTop))
  check('home: no old hero/stats block', !home.hasHero && !home.hasStats)
  check('home: mobile filters start collapsed', home.toggle === 'false' && home.bodyDisplay === 'none', JSON.stringify(home))

  // 3. Info page holds the pipeline, stat band and StatsPanel.
  await navigate('/info', { width: 1280, height: 1000, theme: 'dark' })
  const infoPage = JSON.parse(
    await evaluate(`JSON.stringify({
      h1: document.querySelector('h1')?.textContent?.trim() ?? null,
      pipeline: !!document.querySelector('.pipeline-diagram'),
      stats: !!document.querySelector('.stats-panel'),
      demand: !!document.querySelector('.demand'),
    })`),
  )
  check('info: h1', infoPage.h1 === 'Data and statistics', String(infoPage.h1))
  check('info: pipeline + stats + demand', infoPage.pipeline && infoPage.stats && infoPage.demand, JSON.stringify(infoPage))
  await evaluate(`document.querySelector('.pipeline-section')?.scrollIntoView({ block: 'center' })`)
  await sleep(300)
  await screenshot('info-pipeline-1280')

  // 4. About has a plain-language explanation.
  await navigate('/about', { width: 1280, height: 1000, theme: 'dark' })
  const aboutText = await evaluate(`document.body.innerText.toLowerCase()`)
  check('about: plain-language block', aboutText.includes('plain language') || (aboutText.includes('what it does') && aboutText.includes('medical advice')))
  await evaluate(`document.querySelector('.architecture-figure')?.scrollIntoView({ block: 'center' })`)
  await sleep(300)
  await screenshot('about-architecture-1280')

  // 5. Match contradiction: male + pregnant must be rejected before any results.
  await navigate('/match', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  await evaluate(`(() => {
    const labelFor = (text) => [...document.querySelectorAll('label')].find((l) => l.textContent.trim().toLowerCase().includes(text));
    const setSelect = (text, value) => {
      const label = labelFor(text); const el = label && document.getElementById(label.htmlFor);
      if (!el) return false;
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, value);
      el.dispatchEvent(new Event('change', { bubbles: true })); return true;
    };
    const setInput = (text, value) => {
      const label = labelFor(text); const el = label && document.getElementById(label.htmlFor);
      if (!el) return false;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
      el.dispatchEvent(new Event('input', { bubbles: true })); return true;
    };
    setInput('age', '50'); setSelect('sex', 'male'); setSelect('pregnant', 'yes');
  })()`)
  await sleep(300)
  await clickText('Match trials')
  await sleep(700)
  const matchContradiction = JSON.parse(
    await evaluate(`JSON.stringify({
      error: [...document.querySelectorAll('[role=alert], .error')].map((e) => e.innerText).join(' '),
      panels: document.querySelectorAll('.verdict-panel').length,
    })`),
  )
  check('match: male+pregnant shows an error', /cannot be both male and pregnant/i.test(matchContradiction.error), matchContradiction.error.slice(0, 120))
  check('match: contradiction makes no results', matchContradiction.panels === 0)
  // Correcting sex to female and adding a condition runs the match and renders
  // panels: a structured-only profile is now refused (a match needs free text).
  await evaluate(`(() => {
    const label = [...document.querySelectorAll('label')].find((l) => l.textContent.trim().toLowerCase().startsWith('sex'));
    const el = label && document.getElementById(label.htmlFor);
    if (!el) return false;
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, 'female');
    el.dispatchEvent(new Event('change', { bubbles: true })); return true;
  })()`)
  await evaluate(`(() => {
    const label = [...document.querySelectorAll('label')].find((l) => l.textContent.trim().toLowerCase().startsWith('conditions'));
    const el = label && document.getElementById(label.htmlFor);
    if (!el) return false;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'breast cancer');
    el.dispatchEvent(new Event('input', { bubbles: true })); return true;
  })()`)
  await sleep(300)
  await clickText('Match trials')
  // Wait for the request to land, then for panels. A fixed sleep is flaky:
  // this can be a cold API and a longer match.
  let matchPositive = 0
  for (let i = 0; i < 24; i += 1) {
    await sleep(500)
    matchPositive = await evaluate(`document.querySelectorAll('.verdict-panel').length`)
    if (matchPositive > 0) break
  }
  const matchDiagnostics = JSON.parse(
    await evaluate(`JSON.stringify({
      errors: [...document.querySelectorAll('[role=alert], .error, .form-error')].map((e) => e.innerText.trim()).join(' | '),
      status: document.querySelector('[role=status]')?.innerText?.trim() ?? '',
      button: [...document.querySelectorAll('button')].map((b) => b.textContent.trim()).find((t) => /match/i.test(t)) ?? '',
      sex: (() => { const l = [...document.querySelectorAll('label')].find((x) => x.textContent.trim().toLowerCase().startsWith('sex')); const el = l && document.getElementById(l.htmlFor); return el ? el.value : null; })(),
      panels: document.querySelectorAll('.verdict-panel').length,
    })`),
  )
  check(
    'match: female+yes runs',
    matchPositive > 0,
    JSON.stringify({ ...matchDiagnostics, api: apiCalls.slice(-4), console: consoleErrors.slice(0, 2) }),
  )

  // Print check: under print media the eligibility summary replaces the
  // interactive match output (form hidden, summary visible). Skipped when
  // the match itself never rendered; a missing summary after a match fails.
  if (matchPositive > 0) {
    await send('Emulation.setEmulatedMedia', { media: 'print', features: [] })
    const printState = JSON.parse(
      await evaluate(`JSON.stringify({
        summary: (() => { const el = document.querySelector('.print-summary'); return el ? getComputedStyle(el).display : null; })(),
        form: (() => { const el = document.querySelector('.match-form'); return el ? getComputedStyle(el).display : null; })(),
      })`),
    )
    check(
      'match: print media shows summary and hides form',
      printState.summary !== null && printState.summary !== 'none' && printState.form === 'none',
      JSON.stringify(printState),
    )
    await screenshot('match-print-summary')
    await send('Emulation.setEmulatedMedia', {
      media: 'screen',
      features: [
        { name: 'prefers-color-scheme', value: 'dark' },
        { name: 'prefers-reduced-motion', value: 'no-preference' },
      ],
    })
  } else {
    console.log('SKIP match: print media (no successful match)')
  }

  // 6. Search results explain their ranking.
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  await sleep(1800)
  const ranked = JSON.parse(
    await evaluate(`JSON.stringify({
      why: !!document.querySelector('.ranking-explanation'),
      toggle: [...document.querySelectorAll('button')].find((b) => /ranking detail/i.test(b.textContent || ''))?.getAttribute('aria-expanded') ?? null,
      expansions: /expansion/i.test(document.body.innerText),
    })`),
  )
  check('search: results state why they ranked', ranked.why, JSON.stringify(ranked))
  check('search: ranking detail starts collapsed', ranked.toggle === 'false', String(ranked.toggle))
  await clickText('Ranking detail')
  await sleep(500)
  const detail = JSON.parse(
    await evaluate(`JSON.stringify({
      rows: document.querySelectorAll('table tbody tr').length,
      region: [...document.querySelectorAll('[role=region]')].some((r) => r.getAttribute('tabindex') === '0'),
      caption: document.querySelector('table caption')?.textContent ?? '',
    })`),
  )
  check('search: ranking table has term rows', detail.rows > 0, JSON.stringify(detail))
  check('search: ranking table is a keyboard region', detail.region, JSON.stringify(detail))
  // Bring the open panel into the viewport before capturing it.
  await evaluate(
    `document.querySelector('.ranking-explanation')?.scrollIntoView({ block: 'center' })`,
  )
  await sleep(400)
  await screenshot('search-ranking-open')

  // 6b. Comparison: pick two trials, put their briefs side by side, print.
  // Skipped when the results carry fewer than two comparable trials; a
  // missing comparison after two picks fails.
  const picked = JSON.parse(
    await evaluate(`JSON.stringify((() => {
      const boxes = [...document.querySelectorAll('input[type="checkbox"][aria-label^="Compare "]')];
      if (boxes.length >= 2) { boxes[0].click(); boxes[1].click(); }
      const open = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Compare trials');
      return {
        boxes: boxes.length,
        label: document.querySelector('.compare-bar__label')?.textContent.trim() ?? null,
        openDisabled: open ? open.disabled : null,
      };
    })())`),
  )
  if (picked.boxes >= 2) {
    check(
      'search: two trials pickable for comparison',
      picked.label === 'Compare (2/3)' && picked.openDisabled === false,
      JSON.stringify(picked),
    )
    await clickText('Compare trials')
    await sleep(500)
    const compareView = JSON.parse(
      await evaluate(`JSON.stringify({
        rows: document.querySelectorAll('.trial-compare__table tbody tr').length,
        text: document.querySelector('.trial-compare')?.textContent ?? '',
      })`),
    )
    check(
      'search: comparison table lists brief facts',
      compareView.rows >= 10 && /Enrollment/.test(compareView.text) && !/\bscore\b/i.test(compareView.text),
      JSON.stringify({ rows: compareView.rows }),
    )
    // Print check: under print media the print-only comparison replaces
    // the search page (hero and screen table hidden).
    await send('Emulation.setEmulatedMedia', { media: 'print', features: [] })
    const printState = JSON.parse(
      await evaluate(`JSON.stringify({
        compare: (() => { const el = document.querySelector('.print-compare'); return el ? getComputedStyle(el).display : null; })(),
        hero: (() => { const el = document.querySelector('.search-hero'); return el ? getComputedStyle(el).display : null; })(),
        screen: (() => { const el = document.querySelector('.trial-compare'); return el ? getComputedStyle(el).display : null; })(),
      })`),
    )
    check(
      'search: print media shows comparison and hides the search page',
      printState.compare !== null && printState.compare !== 'none' && printState.hero === 'none' && printState.screen === 'none',
      JSON.stringify(printState),
    )
    await screenshot('search-compare-print')
    await send('Emulation.setEmulatedMedia', {
      media: 'screen',
      features: [
        { name: 'prefers-color-scheme', value: 'dark' },
        { name: 'prefers-reduced-motion', value: 'no-preference' },
      ],
    })
  } else {
    console.log('SKIP search: comparison (fewer than two compare checkboxes)')
  }

  // 6c. Saved searches: save on this device, move away, restore, delete.
  // Polls with the same sleep-loop shape as openTrialSheet instead of
  // fixed sleeps, because the search, restore and hash write are async.
  async function waitForSavedSearchState(expression) {
    for (let i = 0; i < 40; i += 1) {
      if (await evaluate(expression)) return true
      await sleep(250)
    }
    return false
  }
  async function openSavedSearches() {
    return evaluate(`(() => {
      const summary = document.querySelector('.saved-searches summary');
      if (!summary) return false;
      summary.scrollIntoView({ block: 'center' });
      summary.click();
      return true;
    })()`)
  }
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  const saveReady = await waitForSavedSearchState(
    `(() => {
      const button = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Save current search');
      return !!button && !button.disabled;
    })()`,
  )
  check('search: save current search enabled after a search', saveReady)
  await openSavedSearches()
  await clickText('Save current search')
  const rowListed = await waitForSavedSearchState(
    `(() => {
      const row = document.querySelector('.saved-searches__row');
      return !!row && row.textContent.includes('diabetes') && /Restore/.test(row.textContent) && /Delete/.test(row.textContent);
    })()`,
  )
  check('search: saved search listed on this device', rowListed)
  await evaluate(`document.querySelector('.saved-searches')?.scrollIntoView({ block: 'center' })`)
  await sleep(300)
  await screenshot('search-saved-searches')

  // Move away to a different search, then restore the saved one.
  await navigate('/search#q=asthma', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  const asthmaShown = await waitForSavedSearchState(
    `document.querySelector('#trial-search')?.value === 'asthma'`,
  )
  check('search: a different search can be shown after saving', asthmaShown)
  await openSavedSearches()
  await clickText('Restore')
  const inputRestored = await waitForSavedSearchState(
    `document.querySelector('#trial-search')?.value === 'diabetes'`,
  )
  check('search: restore puts the saved query back in the input', inputRestored)
  const hashSynced = await waitForSavedSearchState(
    `new URLSearchParams(window.location.hash.slice(1)).get('q') === 'diabetes'`,
  )
  check('search: restore syncs the saved query into the hash', hashSynced)
  const restoredCall = apiCalls.filter((call) => call.includes('/api/v1/search')).slice(-1)[0] ?? ''
  check(
    'search: restore re-runs the saved query',
    /[?&]q=diabetes(?:&|$)/.test(restoredCall) || restoredCall.includes('q=diabetes'),
    restoredCall,
  )
  const resultsBack = await waitForSavedSearchState(
    `!!document.querySelector('.result-card')`,
  )
  check('search: restored results are shown', resultsBack)

  // Delete the saved search and confirm storage is empty.
  await clickText('Delete')
  const rowGone = await waitForSavedSearchState(
    `!document.querySelector('.saved-searches__row')`,
  )
  check('search: deleted saved search leaves the list', rowGone)
  const storedLeft = await evaluate(
    `JSON.parse(window.localStorage.getItem('trialscope-saved-searches') ?? '[]').length`,
  )
  check('search: deleted saved search leaves storage', storedLeft === 0, String(storedLeft))

  // 6d. Nearby: a proximity point sends lat/lon, shows distances on the
  // results and offers ordering by distance; a radius rides along with it.
  // The point alone (no radius) goes first, because a 25 km radius can
  // legitimately narrow a query to no results.
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  const geoReady = await waitForSavedSearchState(
    `!!document.querySelector('.result-card')`,
  )
  check('search: results shown before the nearby check', geoReady)
  const advancedOpened = await evaluate(`(() => {
    const summary = document.querySelector('.advanced-options summary');
    if (!summary) return false;
    summary.scrollIntoView({ block: 'center' });
    summary.click();
    return !!document.querySelector('.advanced-options[open]');
  })()`)
  check('search: advanced options open for the nearby fields', advancedOpened)
  const setNearbyField = (id, value) => evaluate(`(() => {
    const el = document.getElementById('${id}');
    if (!el) return false;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '${value}');
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`)
  await setNearbyField('nearby-latitude', '51.05')
  await setNearbyField('nearby-longitude', '3.71667')
  await clickText('Apply nearby')
  const geoApplied = await waitForSavedSearchState(
    `[...document.querySelectorAll('button')].some((b) => (b.getAttribute('aria-label') ?? '').startsWith('Remove nearby filter'))`,
  )
  check('search: nearby point shows its removable chip', geoApplied)
  const geoDistanceShown = await waitForSavedSearchState(
    `/km away/i.test(document.body.innerText)`,
  )
  check('search: nearby shows a distance on the results', geoDistanceShown)
  const geoCall = apiCalls.filter((call) => call.includes('/api/v1/search')).slice(-1)[0] ?? ''
  check(
    'search: nearby sends lat and lon',
    /[?&]lat=51\.05(?:&|$)/.test(geoCall) && /[?&]lon=3\.71667(?:&|$)/.test(geoCall),
    geoCall,
  )
  const distanceSortOffered = await evaluate(
    `[...document.querySelector('#search-sort')?.options ?? []].some((o) => o.value === 'distance')`,
  )
  check('search: distance order offered with a nearby point', distanceSortOffered)
  await evaluate(`document.querySelector('.result-card')?.scrollIntoView({ block: 'start' })`)
  await sleep(300)
  await screenshot('search-nearby')
  await setNearbyField('nearby-radius', '25')
  await clickText('Apply nearby')
  for (let i = 0; i < 40; i += 1) {
    const call = apiCalls.filter((c) => c.includes('/api/v1/search')).slice(-1)[0] ?? ''
    if (/[?&]radius_km=25(?:&|$)/.test(call) && /[?&]lat=51\.05(?:&|$)/.test(call)) break
    await sleep(250)
  }
  const radiusCall = apiCalls.filter((call) => call.includes('/api/v1/search')).slice(-1)[0] ?? ''
  check(
    'search: nearby radius sent with the point',
    /[?&]radius_km=25(?:&|$)/.test(radiusCall) && /[?&]lat=51\.05(?:&|$)/.test(radiusCall),
    radiusCall,
  )

  // 7. Trial sheet: raw term links, panel, underline hierarchy, zoom.
  await navigate('/search#q=diabetes', { width: 1280, height: 1000, theme: 'dark', motion: 'no-preference' })
  await openTrialSheet()
  await sleep(700)
  const trial = JSON.parse(
    await evaluate(`JSON.stringify({
      dialog: !!document.querySelector('[role=dialog]'),
      rawTerms: document.querySelectorAll('.eligibility-text .term-link').length,
      parsedTerms: document.querySelectorAll('.parsed-text .term-link').length,
      keyTerms: document.querySelectorAll('.term-chip').length,
      markBorder: (() => { const m = document.querySelector('.criterion-mark'); return m ? getComputedStyle(m).borderBottomWidth : null; })(),
      markDecoration: (() => { const m = document.querySelector('.criterion-mark'); return m ? getComputedStyle(m).textDecorationLine : null; })(),
      termDecoration: (() => { const t = document.querySelector('.eligibility-text .term-link:not(.term-link--key)'); return t ? getComputedStyle(t).textDecorationLine : 'none'; })(),
      fhirHref: (() => { const a = [...document.querySelectorAll('a[href]')].find((x) => x.textContent.trim().startsWith('FHIR R4 ResearchStudy')); return a ? a.getAttribute('href') : null; })(),
      evidence: (() => {
        const section = document.querySelector('[aria-labelledby="trial-evidence-heading"]');
        if (!section) return null;
        return {
          heading: document.querySelector('#trial-evidence-heading')?.textContent.trim() ?? null,
          text: (section.textContent ?? '').replace(/\\s+/g, ' ').trim(),
          links: [...section.querySelectorAll('a[href]')].map((a) => ({
            text: (a.textContent ?? '').trim(),
            href: a.getAttribute('href'),
            target: a.getAttribute('target'),
            rel: a.getAttribute('rel') ?? '',
          })),
        };
      })(),
    })`),
  )
  check('trial: dialog open', trial.dialog)
  check(
    'trial: FHIR export link present',
    typeof trial.fhirHref === 'string' && /\/api\/v1\/trial\/NCT\d+\/fhir$/.test(trial.fhirHref),
    String(trial.fhirHref),
  )
  // Publications panel: the opened trial may or may not carry linked
  // references, so accept either PMID record links or the empty-state NCT
  // search links. Every link must stay an external, opener-safe link to
  // PubMed or Europe PMC, and the panel must not claim a linked publication
  // reports this trial's results. Links are inspected, never followed.
  const evidenceLinks = Array.isArray(trial.evidence?.links) ? trial.evidence.links : []
  const evidenceIsEmptyState = /No publications are linked in the registry record\./.test(trial.evidence?.text ?? '')
  const evidenceSearchLinksOk = evidenceLinks.some((link) => /^https:\/\/pubmed\.ncbi\.nlm\.nih\.gov\/\?term=NCT\d+$/.test(link.href ?? ''))
    && evidenceLinks.some((link) => /^https:\/\/europepmc\.org\/search\?query=NCT\d+$/.test(link.href ?? ''))
  const evidenceRecordLinksOk = evidenceLinks.length > 0 && evidenceLinks.every((link) =>
    /^https:\/\/(pubmed\.ncbi\.nlm\.nih\.gov\/\d+\/|europepmc\.org\/article\/MED\/\d+$)/.test(link.href ?? ''),
  )
  const evidenceLinksSafe = evidenceLinks.length > 0
    && evidenceLinks.every((link) => link.target === '_blank' && /(?:^|\s)(noopener|noreferrer)(?:\s|$)/.test(link.rel ?? ''))
  const evidenceWordingOk = /not a statement that it reports this trial/.test(trial.evidence?.text ?? '')
  check(
    'trial: publications panel links are safe and external',
    trial.evidence?.heading === 'Publications linked to this trial'
      && evidenceLinksSafe
      && (evidenceIsEmptyState ? evidenceSearchLinksOk : evidenceRecordLinksOk)
      && evidenceWordingOk,
    JSON.stringify({
      heading: trial.evidence?.heading ?? null,
      empty: evidenceIsEmptyState,
      searchOk: evidenceSearchLinksOk,
      recordOk: evidenceRecordLinksOk,
      safe: evidenceLinksSafe,
      wording: evidenceWordingOk,
      links: evidenceLinks,
    }).slice(0, 500),
  )
  await screenshot('trial-sheet-1280')
  check('trial: raw criteria have clickable terms', trial.rawTerms > 0, String(trial.rawTerms))
  check('trial: parsed criteria have clickable terms', trial.parsedTerms > 0)
  check('trial: key-term chips present', trial.keyTerms > 0, String(trial.keyTerms))
  // The criterion spans must not be underlined at all: an underline on every
  // parsed span is what made the accent underline on terms meaningless.
  check(
    'trial: criterion spans are not underlined',
    trial.markBorder === '0px' && !String(trial.markDecoration).includes('underline'),
    JSON.stringify({ border: trial.markBorder, decoration: trial.markDecoration }),
  )
  check(
    'trial: non-key terms are not underlined at rest',
    trial.termDecoration === 'none',
    String(trial.termDecoration),
  )

  // The affordance appears on hover. Move a real pointer over a raw-text term
  // and require an underline, so "terms became invisible" is caught too.
  const termPoint = JSON.parse(
    await evaluate(`(() => {
      const t = document.querySelector('.eligibility-text .term-link:not(.term-link--key)') || document.querySelector('.eligibility-text .term-link');
      if (!t) return 'null';
      t.scrollIntoView({ block: 'center' });
      const r = t.getBoundingClientRect();
      return JSON.stringify({ x: r.x + r.width / 2, y: r.y + r.height / 2 });
    })()`),
  )
  if (termPoint) {
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: termPoint.x, y: termPoint.y })
    await sleep(300)
    const hoverDecoration = await evaluate(
      `(() => { const t = document.querySelector('.eligibility-text .term-link:hover') || document.querySelector('.eligibility-text .term-link'); return t ? getComputedStyle(t).textDecorationLine : 'none'; })()`,
    )
    check(
      'trial: terms underline on hover',
      String(hoverDecoration).includes('underline'),
      String(hoverDecoration),
    )
  } else {
    check('trial: terms underline on hover', false, 'no raw-text term found')
  }

  // Open a raw-text term.
  await evaluate(`document.querySelector('.eligibility-text .term-link')?.click()`)
  await sleep(700)
  const panel = JSON.parse(
    await evaluate(`JSON.stringify({
      open: !!document.querySelector('#reference-panel'),
      source: document.querySelector('.reference-panel__source a')?.href ?? null,
      disclaimer: document.querySelector('.reference-panel__disclaimer')?.textContent ?? '',
      active: document.activeElement?.className ?? '',
    })`),
  )
  check('reference: raw term opens panel', panel.open && !!panel.source, JSON.stringify(panel))
  check('reference: panel has disclaimer', /not medical advice/i.test(panel.disclaimer))

  // Zoom: move the mouse over the first stage and measure the transform and bounds.
  const stage = JSON.parse(
    await evaluate(`(() => {
      const el = document.querySelector('.criteria-stage');
      const svg = el?.closest('svg');
      if (!el || !svg) return 'null';
      el.scrollIntoView({ block: 'center' });
      const r = el.getBoundingClientRect();
      return JSON.stringify({ x: r.x + r.width / 2, y: r.y + r.height / 2 });
    })()`),
  )
  if (stage) {
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: stage.x, y: stage.y })
    await sleep(450)
    const zoom = JSON.parse(
      await evaluate(`(() => {
        const el = document.querySelector('.criteria-stage');
        const svg = el?.closest('svg');
        const r = el.getBoundingClientRect();
        const s = svg.getBoundingClientRect();
        const m = getComputedStyle(el).transform;
        const scale = m.startsWith('matrix(') ? Number(m.slice(7).split(',')[0]) : 1;
        return JSON.stringify({ scale, inside: r.left >= s.left - 1 && r.right <= s.right + 1 && r.top >= s.top - 1 && r.bottom <= s.bottom + 1 });
      })()`),
    )
    check('zoom: hover scale is at least 1.3', zoom.scale >= 1.3, String(zoom.scale))
    check('zoom: stage stays inside the drawing', zoom.inside, JSON.stringify(zoom))
    await screenshot('trial-schematic-hover')
  } else {
    check('zoom: stage found', false)
  }
  // Escape closes only the panel; the sheet stays open.
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 })
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 })
  await sleep(400)
  const afterEscape = JSON.parse(
    await evaluate(`JSON.stringify({ panel: !!document.querySelector('#reference-panel'), dialog: !!document.querySelector('[role=dialog]'), active: document.activeElement?.className ?? '' })`),
  )
  check('reference: Escape closes panel only', !afterEscape.panel && afterEscape.dialog, JSON.stringify(afterEscape))
  check('reference: focus returns to the term', afterEscape.active.includes('term-link'), afterEscape.active)

  // 8. Schematic geometry invariants at desktop and phone widths.
  for (const width of [1280, 390]) {
    await navigate('/match', { width, height: width < 600 ? 844 : 1000, theme: 'dark', wait: 2400 })
    await evaluate(`document.querySelector('.eligibility-figure')?.scrollIntoView({ block: 'center' })`)
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 })
    await sleep(350)
    await auditSchematics(`match-flow ${width}`)
    if (width === 1280) await screenshot('match-flow-1280')
    if (width === 390) await screenshot('match-flow-390')
  }
  for (const width of [1280, 390]) {
    await navigate('/search#q=diabetes', { width, height: width < 600 ? 844 : 1000, theme: 'dark', wait: 2400 })
    await openTrialSheet()
    await sleep(700)
    await evaluate(`document.querySelector('figure.criteria-figure')?.scrollIntoView({ block: 'center' })`)
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 })
    await sleep(350)
    await auditSchematics(`trial-schematic ${width}`)
    if (width === 1280) await screenshot('trial-schematic-rest')
    if (width === 390) await screenshot('trial-schematic-390')
  }

  // 9. Static route shell for the new /info page.
  await navigate('/info', { width: 1280, height: 1000, theme: 'dark' })
  const infoTitle = await evaluate(`document.title`)
  check('info: rendered title', infoTitle === 'Data and statistics - TrialScope', infoTitle)

  console.log(failures.length === 0 ? '\nbrowser QA: OK' : `\nbrowser QA: ${failures.length} failure(s)`)
  process.exitCode = failures.length === 0 ? 0 : 1
} finally {
  ws.close()
  chrome.kill()
  local?.server.close()
  try {
    rmSync(profile, { recursive: true, force: true })
  } catch {}
}
