#!/usr/bin/env node
/**
 * Local TrialScope stack: the Rust API server plus the built static site with
 * a same-origin `/api/*` proxy, so the app runs exactly as it does behind the
 * CDN (minus CloudFront). Live cloud hosting is paused (2026-12-28); this is
 * the supported way to run the product until a new deployment target is
 * chosen. See docs/runbooks/local-testing.md.
 *
 * Usage (from the repository root; recommended inside WSL2 Ubuntu):
 *   node scripts/local_stack.mjs                 # server + web, Ctrl-C stops both
 *   node scripts/local_stack.mjs --check         # start, run public_smoke.py, stop; exit code
 *   node scripts/local_stack.mjs --server-only   # API server only
 *   node scripts/local_stack.mjs --web-only      # static web + proxy only (server must be running)
 *   node scripts/local_stack.mjs --build-only    # ensure the server binary and web/dist exist
 * Options:
 *   --rebuild             rebuild the server binary and web/dist first
 *   --server-port N       API port on 127.0.0.1 (default 8080; env LOCAL_SERVER_PORT)
 *   --web-port N          web port on 127.0.0.1 (default 3000; env LOCAL_WEB_PORT)
 *   --index-dir DIR       index directory (default data/indexes/v2)
 *   --store-dir DIR       parsed store directory (default data/parsed/v1)
 *   --rules-dir DIR       eligibility rules directory (default data/eligibility/v3)
 *   --smoke-origin URL    expected canonical/og origin for --check (default: the
 *                         origin embedded in the built web/dist/info/index.html)
 *
 * Everything binds 127.0.0.1 only, no secrets, no network access at runtime.
 * Default/--check/--server-only spawn the Linux Rust binary from
 * target/release, so they must run inside WSL2 (or Linux). --web-only and
 * --build-only work on any Node 18+.
 */
import { spawn } from 'node:child_process'
import { createReadStream, existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { createServer, request as httpRequest } from 'node:http'
import { connect } from 'node:net'
import { homedir } from 'node:os'
import { delimiter, dirname, extname, join, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const argv = process.argv.slice(2)
const flag = (name) => argv.includes(name)
const opt = (name, fallback) => {
  const i = argv.indexOf(name)
  if (i === -1) return fallback
  const value = argv[i + 1]
  if (value === undefined || value.startsWith('--')) {
    console.error(`local_stack: ${name} needs a value`)
    process.exit(2)
  }
  return value
}

const HOST = '127.0.0.1'
const DEFAULT_ORIGIN = 'https://trialscope.noblechicken.me'
const serverPort = Number(opt('--server-port', process.env.LOCAL_SERVER_PORT ?? '8080'))
const webPort = Number(opt('--web-port', process.env.LOCAL_WEB_PORT ?? '3000'))
const INDEX_DIR = resolve(root, opt('--index-dir', 'data/indexes/v2'))
const STORE_DIR = resolve(root, opt('--store-dir', 'data/parsed/v1'))
const RULES_DIR = resolve(root, opt('--rules-dir', 'data/eligibility/v3'))
const DIST_DIR = resolve(root, 'web/dist')
const SERVER_BIN = resolve(root, 'target/release/browspriv-server')
const REBUILD = flag('--rebuild')

const BUILD_ONLY = flag('--build-only')
const mode = BUILD_ONLY ? 'build' : flag('--check') ? 'check' : flag('--server-only') ? 'server' : flag('--web-only') ? 'web' : 'all'
const wantsServer = mode === 'all' || mode === 'check' || mode === 'server'
const wantsWeb = mode === 'all' || mode === 'check' || mode === 'web'
const quietServerLogs = mode === 'check'

const serverOrigin = `http://${HOST}:${serverPort}`
const webOrigin = `http://${HOST}:${webPort}`

const sleep = (ms) => new Promise((resolvePromise) => setTimeout(resolvePromise, ms))

let shuttingDown = false
let serverChild = null
let serverExit = null
let serverSpawnError = null
let serverLog = ''
let serverWasHealthy = false
let webServer = null
let smokeChild = null

function fail(message) {
  return new Error(message)
}

function log(message) {
  console.error(`local_stack: ${message}`)
}

function isPortNumber(value, label) {
  if (!Number.isInteger(value) || value < 1 || value > 65535) {
    throw fail(`${label} must be an integer between 1 and 65535 (got ${value})`)
  }
}

function findCommand(candidates) {
  const exts = process.platform === 'win32' ? ['.exe', '.cmd', '.bat', ''] : ['']
  for (const candidate of candidates) {
    if (candidate.includes('/') || candidate.includes('\\')) {
      if (existsSync(candidate)) return candidate
      continue
    }
    const dirs = (process.env.PATH ?? '').split(delimiter).filter(Boolean)
    for (const dir of dirs) {
      for (const ext of exts) {
        const full = join(dir, candidate + ext)
        if (existsSync(full)) return full
      }
    }
  }
  return null
}

function runCommand(command, commandArgs, { cwd = root, env = process.env, label } = {}) {
  return new Promise((resolvePromise, reject) => {
    const child = spawn(command, commandArgs, { cwd, env, stdio: 'inherit' })
    child.on('error', reject)
    child.on('exit', (code, signal) => {
      if (code === 0) resolvePromise()
      else reject(fail(`${label ?? command} failed (${signal ? `signal ${signal}` : `exit ${code}`})`))
    })
  })
}

function requireDataDir(label, dir, requiredFile) {
  if (!existsSync(dir) || !statSync(dir).isDirectory()) {
    throw fail(
      `missing ${label} directory ${dir}\n` +
        '  The data directories under data/ are gitignored and must exist locally.\n' +
        '  See docs/runbooks/local-testing.md (data checks) and docs/runbooks/rebuild-index.md.',
    )
  }
  const file = join(dir, requiredFile)
  if (!existsSync(file)) {
    throw fail(`missing ${label} file ${file}; ${dir} does not look like the expected artifact directory`)
  }
}

function checkDataDirs() {
  requireDataDir('index', INDEX_DIR, 'index.manifest.txt')
  requireDataDir('store', STORE_DIR, 'docs.jsonl.zst')
  requireDataDir('rules', RULES_DIR, 'rules.jsonl.zst')
}

async function ensureServerBuild() {
  if (existsSync(SERVER_BIN) && !REBUILD) return
  const cargo = findCommand([join(homedir(), '.cargo/bin/cargo'), '/usr/local/cargo/bin/cargo', 'cargo'])
  if (!cargo) {
    throw fail(
      `server binary ${SERVER_BIN} is missing and cargo was not found on PATH.\n` +
        '  Install the Rust toolchain (https://rustup.rs) in WSL2 and re-run, or copy a release binary into target/release/.',
    )
  }
  log('building browspriv-server: cargo build --release -p browspriv-server')
  await runCommand(cargo, ['build', '--release', '-p', 'browspriv-server'], { label: 'cargo build -p browspriv-server' })
}

async function ensureWebBuild() {
  const distIndex = join(DIST_DIR, 'index.html')
  if (!existsSync(distIndex) || REBUILD) {
    const npm = findCommand(process.platform === 'win32' ? ['npm.cmd', 'npm'] : ['npm'])
    if (!npm) throw fail('web/dist is missing and npm was not found on PATH; install Node 20+ (or WSL Node 18+).')
    if (!existsSync(join(root, 'web/node_modules'))) {
      log('installing web dependencies: npm ci')
      await runCommand(npm, ['ci'], { cwd: join(root, 'web'), label: 'npm ci' })
    }
    log('building web/dist: VITE_API_BASE= npm run build')
    await runCommand(npm, ['run', 'build'], {
      cwd: join(root, 'web'),
      env: { ...process.env, VITE_API_BASE: '' },
      label: 'npm run build',
    })
  }
  // Same-origin build guard: the bundle must call /api/... through this proxy,
  // not http://localhost:8080 directly (web/src/api.ts default when
  // VITE_API_BASE is unset). A plain `npm run build` ships that default.
  const assetsDir = join(DIST_DIR, 'assets')
  if (existsSync(assetsDir)) {
    const offenders = readdirSync(assetsDir)
      .filter((name) => name.endsWith('.js'))
      .filter((name) => readFileSync(join(assetsDir, name), 'utf8').includes('http://localhost:8080'))
    if (offenders.length > 0) {
      throw fail(
        `web/dist was built without VITE_API_BASE= (API base localhost:8080 in ${offenders.join(', ')}).\n` +
          '  Rebuild with: node scripts/local_stack.mjs --build-only --rebuild',
      )
    }
  }
}

function builtOrigin() {
  try {
    const info = readFileSync(join(DIST_DIR, 'info/index.html'), 'utf8')
    const match = info.match(/<link rel="canonical" href="([^"]+)\/info"/)
    if (match) return match[1]
  } catch {
    // fall through to the production origin
  }
  return DEFAULT_ORIGIN
}

function portInUse(port) {
  return new Promise((resolvePromise) => {
    const socket = connect({ host: HOST, port })
    const finish = (value) => {
      socket.destroy()
      resolvePromise(value)
    }
    socket.setTimeout(400, () => finish(false))
    socket.once('connect', () => finish(true))
    socket.once('error', () => finish(false))
  })
}

function httpRequestP(url, { method = 'GET', headers = {}, body = null, timeoutMs = 5000 } = {}) {
  return new Promise((resolvePromise, reject) => {
    const request = httpRequest(url, { method, headers, timeout: timeoutMs }, (response) => {
      const chunks = []
      response.on('data', (chunk) => chunks.push(chunk))
      response.on('end', () => resolvePromise({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }))
    })
    request.on('timeout', () => request.destroy(fail(`request timed out: ${url}`)))
    request.on('error', reject)
    if (body) request.write(body)
    request.end()
  })
}

function pipeServerStream(stream, target, prefix) {
  let pending = ''
  stream.setEncoding('utf8')
  stream.on('data', (chunk) => {
    serverLog = (serverLog + chunk).slice(-20000)
    if (target === null) return
    pending += chunk
    let newline = pending.indexOf('\n')
    while (newline !== -1) {
      target.write(`${prefix}${pending.slice(0, newline)}\n`)
      pending = pending.slice(newline + 1)
      newline = pending.indexOf('\n')
    }
  })
  stream.on('end', () => {
    if (target !== null && pending) target.write(`${prefix}${pending}\n`)
  })
}

function startServer() {
  serverChild = spawn(SERVER_BIN, [], {
    cwd: root,
    env: {
      ...process.env,
      BROWS_PRIV_INDEX_DIR: INDEX_DIR,
      BROWS_PRIV_STORE_DIR: STORE_DIR,
      BROWS_PRIV_RULES_DIR: RULES_DIR,
      BROWS_PRIV_ADDR: `${HOST}:${serverPort}`,
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  serverChild.on('error', (error) => {
    serverSpawnError = error
  })
  serverChild.on('exit', (code, signal) => {
    serverExit = { code, signal }
    if (!shuttingDown && serverWasHealthy) {
      log(`server exited unexpectedly (${signal ? `signal ${signal}` : `exit ${code}`})`)
      void shutdown(1)
    }
  })
  pipeServerStream(serverChild.stdout, quietServerLogs ? null : process.stdout, '[server] ')
  pipeServerStream(serverChild.stderr, quietServerLogs ? null : process.stderr, '[server] ')
}

async function waitForServer(timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (serverSpawnError) {
      const hint =
        process.platform === 'win32'
          ? '\n  The server binary is a Linux build; run this script inside WSL2 Ubuntu, not from Windows.'
          : ''
      throw fail(`cannot start ${SERVER_BIN}: ${serverSpawnError.message}${hint}`)
    }
    if (serverExit) {
      throw fail(`server exited before becoming healthy (${serverExit.signal ?? `exit ${serverExit.code}`})\n${serverLog}`)
    }
    try {
      const response = await httpRequestP(`${serverOrigin}/healthz`, { timeoutMs: 1000 })
      if (response.status === 200) {
        serverWasHealthy = true
        return
      }
    } catch {
      // not up yet
    }
    await sleep(150)
  }
  throw fail(`server did not answer ${serverOrigin}/healthz within ${timeoutMs} ms\n${serverLog}`)
}

// Mirrors the `browspriv-spa-rewrite` viewer-request function in
// infra/modules/cdn/main.tf: known routes get their prerendered shell, any
// other extensionless path gets the 404 shell, assets are served as files.
// The route list comes from web/src/lib/staticRoutes.json so a new page cannot
// be missing here; the CloudFront function keeps its own copy of the map and
// must be kept in step when a route is added.
const STATIC_ROUTES = JSON.parse(
  readFileSync(join(root, 'web', 'src', 'lib', 'staticRoutes.json'), 'utf8'),
)
const SHELLS = {
  '/': '/index.html',
  '/search': '/index.html',
  ...Object.fromEntries(
    Object.values(STATIC_ROUTES).map((route) => [route.path, `${route.path}/index.html`]),
  ),
}

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.ico': 'image/x-icon',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.xml': 'application/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
}

// The local proxy forwards the API's own body caps (match and extract are 8 KiB)
// but buffers the request body first; cap that buffer so a stray large POST
// cannot accumulate in memory on the dev machine.
const MAX_PROXY_BODY_BYTES = 64 * 1024

async function proxyApi(request, response) {
  const chunks = []
  let size = 0
  for await (const chunk of request) {
    size += chunk.length
    if (size > MAX_PROXY_BODY_BYTES) {
      response.writeHead(413, { 'content-type': 'application/json', 'cache-control': 'no-store' })
      response.end(
        JSON.stringify({ error: `request body exceeds the local proxy limit of ${MAX_PROXY_BODY_BYTES} bytes` }),
      )
      return
    }
    chunks.push(chunk)
  }
  const body = Buffer.concat(chunks)
  const headers = {}
  if (request.headers.accept) headers.accept = request.headers.accept
  if (request.headers['content-type']) headers['content-type'] = request.headers['content-type']
  let upstream
  try {
    upstream = await new Promise((resolvePromise, reject) => {
      const upstreamRequest = httpRequest(
        { host: HOST, port: serverPort, method: request.method, path: request.url ?? '/', headers },
        (upstreamResponse) => {
          const parts = []
          upstreamResponse.on('data', (part) => parts.push(part))
          upstreamResponse.on('end', () =>
            resolvePromise({
              status: upstreamResponse.statusCode,
              headers: upstreamResponse.headers,
              body: Buffer.concat(parts),
            }),
          )
        },
      )
      upstreamRequest.on('error', reject)
      upstreamRequest.end(body.length > 0 ? body : undefined)
    })
  } catch (error) {
    response.writeHead(502, { 'content-type': 'application/json', 'cache-control': 'no-store' })
    response.end(JSON.stringify({ error: `local proxy failed: ${String(error)}` }))
    return
  }
  response.writeHead(upstream.status, {
    'content-type': upstream.headers['content-type'] ?? 'application/json',
    'cache-control': 'no-store',
  })
  response.end(upstream.body)
}

function serveStatic(request, response) {
  const method = request.method ?? 'GET'
  if (method !== 'GET' && method !== 'HEAD') {
    response.writeHead(405, { allow: 'GET, HEAD' })
    response.end()
    return
  }
  let pathname
  try {
    pathname = decodeURIComponent(new URL(request.url ?? '/', 'http://local').pathname)
  } catch {
    response.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' })
    response.end('bad request')
    return
  }
  const trimmed = pathname.replace(/\/+$/, '') || '/'
  let relative
  if (SHELLS[trimmed]) relative = SHELLS[trimmed]
  else if (!trimmed.split('/').pop().includes('.')) relative = '/404/index.html'
  else relative = trimmed
  const file = resolve(DIST_DIR, `.${relative}`)
  if (!file.startsWith(DIST_DIR + sep) || !existsSync(file) || !statSync(file).isFile()) {
    response.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' })
    response.end('not found')
    return
  }
  response.writeHead(200, {
    'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
    'cache-control': 'no-store',
  })
  if (method === 'HEAD') {
    response.end()
    return
  }
  createReadStream(file).pipe(response)
}

function startWeb() {
  return new Promise((resolvePromise, reject) => {
    webServer = createServer((request, response) => {
      const url = request.url ?? '/'
      if (url === '/api' || url.startsWith('/api/') || url.startsWith('/api?')) {
        proxyApi(request, response).catch((error) => {
          if (!response.headersSent) response.writeHead(502, { 'content-type': 'application/json' })
          response.end(JSON.stringify({ error: `local proxy failed: ${String(error)}` }))
        })
        return
      }
      serveStatic(request, response)
    })
    webServer.once('error', (error) => reject(fail(`cannot listen on ${HOST}:${webPort}: ${error.message}`)))
    webServer.listen(webPort, HOST, () => {
      webServer.removeListener('error', reject)
      resolvePromise()
    })
  })
}

async function waitForWeb(timeoutMs = 10000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    try {
      const response = await httpRequestP(`${webOrigin}/`, { timeoutMs: 1000 })
      if (response.status === 200) return
    } catch {
      // not up yet
    }
    await sleep(100)
  }
  throw fail(`web server did not answer ${webOrigin}/ within ${timeoutMs} ms`)
}

function runSmoke() {
  return new Promise((resolvePromise, reject) => {
    const python = findCommand(['python3', 'python'])
    if (!python) {
      reject(fail('python3 was not found on PATH; scripts/public_smoke.py needs Python 3.10+'))
      return
    }
    const origin = opt('--smoke-origin', builtOrigin())
    const smokeArgs = [join(root, 'scripts/public_smoke.py'), '--base', webOrigin, '--origin', origin]
    log(`running smoke: ${python} scripts/public_smoke.py --base ${webOrigin} --origin ${origin}`)
    smokeChild = spawn(python, smokeArgs, { cwd: root, stdio: 'inherit' })
    let settled = false
    const timer = setTimeout(() => {
      if (settled) return
      settled = true
      try {
        smokeChild.kill('SIGKILL')
      } catch {
        // already gone
      }
      reject(fail('smoke test timed out after 120 s'))
    }, 120000)
    smokeChild.on('error', (error) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      reject(fail(`cannot run smoke test: ${error.message}`))
    })
    smokeChild.on('exit', (code, signal) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      smokeChild = null
      if (code === 0) resolvePromise()
      else reject(fail(`smoke test failed (${signal ? `signal ${signal}` : `exit ${code}`})`))
    })
  })
}

async function stopServer() {
  if (!serverChild) return
  if (serverChild.exitCode !== null || serverChild.signalCode !== null) return
  await new Promise((resolvePromise) => {
    let done = false
    const finish = () => {
      if (done) return
      done = true
      clearTimeout(timer)
      resolvePromise()
    }
    const timer = setTimeout(() => {
      try {
        serverChild.kill('SIGKILL')
      } catch {
        // already gone
      }
      finish()
    }, 3000)
    serverChild.once('exit', finish)
    try {
      serverChild.kill('SIGTERM')
    } catch {
      finish()
    }
  })
}

async function stopWeb() {
  if (!webServer) return
  const server = webServer
  webServer = null
  await new Promise((resolvePromise) => {
    server.close(() => resolvePromise())
    if (typeof server.closeAllConnections === 'function') server.closeAllConnections()
  })
}

async function shutdown(code) {
  if (shuttingDown) return
  shuttingDown = true
  if (smokeChild && smokeChild.exitCode === null && smokeChild.signalCode === null) {
    try {
      smokeChild.kill('SIGTERM')
    } catch {
      // already gone
    }
  }
  await stopWeb()
  await stopServer()
  process.exit(code)
}

process.on('SIGINT', () => {
  void shutdown(mode === 'check' || mode === 'build' ? 130 : 0)
})
process.on('SIGTERM', () => {
  void shutdown(143)
})

async function main() {
  isPortNumber(serverPort, '--server-port')
  isPortNumber(webPort, '--web-port')
  if (serverPort === webPort && (wantsServer || mode === 'all') && (wantsWeb || mode === 'all')) {
    throw fail('--server-port and --web-port must differ')
  }

  if (mode === 'build') {
    await ensureServerBuild()
    await ensureWebBuild()
    log('builds are ready (target/release/browspriv-server, web/dist)')
    return
  }

  if (wantsServer) {
    checkDataDirs()
    await ensureServerBuild()
    if (await portInUse(serverPort)) {
      throw fail(
        `port ${serverPort} on ${HOST} is already in use.\n` +
          '  Stop the process using it or pass --server-port N (env LOCAL_SERVER_PORT).',
      )
    }
  }
  if (wantsWeb) {
    await ensureWebBuild()
    if (await portInUse(webPort)) {
      throw fail(
        `port ${webPort} on ${HOST} is already in use.\n` +
          '  Stop the process using it or pass --web-port N (env LOCAL_WEB_PORT).',
      )
    }
  }

  if (wantsServer) {
    log(
      `starting server on ${serverOrigin} (index=${INDEX_DIR}, store=${STORE_DIR}, rules=${RULES_DIR})`,
    )
    startServer()
    // Wait for the API before the web port opens, so the first browser
    // request never hits a proxy whose upstream is still loading indexes.
    await waitForServer()
  }
  if (wantsWeb) {
    await startWeb()
    log(`serving web/dist on ${webOrigin} (api -> ${serverOrigin})`)
    await waitForWeb()
  }

  if (mode === 'check') {
    try {
      await runSmoke()
    } catch (error) {
      log(error.message)
      const tail = serverLog.trim().split('\n').slice(-20).join('\n')
      if (tail) log(`server log (tail):\n${tail}`)
      await shutdown(1)
      return
    }
    log('smoke passed')
    await shutdown(0)
    return
  }

  if (mode === 'web' && wantsWeb) {
    try {
      const health = await httpRequestP(`${serverOrigin}/healthz`, { timeoutMs: 1500 })
      if (health.status !== 200) throw fail(`status ${health.status}`)
    } catch {
      log(`warning: no API server answering ${serverOrigin}/healthz; /api/* will return 502 until it is started (make local-server)`)
    }
  }

  log('local stack is running:')
  if (wantsWeb) log(`  web     ${webOrigin}`)
  if (wantsServer) {
    log(`  api     ${serverOrigin} (also proxied at ${wantsWeb ? `${webOrigin}/api` : `${serverOrigin}/api`})`)
    log(`  health  ${serverOrigin}/healthz`)
    log(`  data    index=${INDEX_DIR} store=${STORE_DIR} rules=${RULES_DIR}`)
  }
  log('press Ctrl-C to stop')
  // Keep running until a signal arrives; shutdown() exits the process.
  await new Promise(() => {})
}

main().catch(async (error) => {
  log(error?.message ?? String(error))
  await shutdown(1)
})
