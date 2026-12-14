/**
 * Post-build static route shells for the indexable pages.
 *
 * Vite emits one `dist/index.html` with the site-wide head and an empty
 * `#root`. Crawlers, social unfurls and a visitor without JavaScript should
 * see the route's own title, description, canonical and OG/Twitter tags *and*
 * its body before the bundle runs. This script copies the built shell,
 * replaces only those head tags, and writes the route's static markup into
 * `#root`; the app bundle then hydrates that markup on load. It writes
 * `dist/<route>/index.html`.
 *
 * The body comes from `src/entry-server.tsx`, built by `vite build --ssr` into
 * `dist-ssr/`. That renderer runs with no network and no saved state, so every
 * data-driven part shows its loading state; `src/lib/hydration.ts` decides
 * whether a given visit may hydrate the shell or has to render fresh.
 *
 * A route that is not prerendered here is served the SPA shell, whose canonical
 * points at `/` - which is why `/match` must stay in the list even though the
 * app itself would render it fine.
 *
 * The metadata lives in `src/lib/staticRoutes.json`, shared with `meta.ts`, so
 * the static and client-rendered values cannot drift.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const dist = join(root, 'dist')
const routes = JSON.parse(
  readFileSync(join(root, 'src', 'lib', 'staticRoutes.json'), 'utf8'),
)

// Built by `vite build --ssr src/entry-server.tsx` (see vite.config.ts). The
// renderer is plain ESM, so the script can import it and call it once per
// shell.
const rendererUrl = pathToFileURL(
  join(root, 'node_modules', '.tmp', 'prerender', 'entry-server.mjs'),
)
let renderer
try {
  renderer = await import(rendererUrl.href)
} catch (error) {
  console.error(
    'prerender: node_modules/.tmp/prerender/entry-server.mjs is missing; run `vite build --ssr src/entry-server.tsx` first',
  )
  throw error
}
const { renderStaticPage, renderNotFoundPage } = renderer

function escapeAttribute(value) {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
}

function replaceTag(html, pattern, replacement) {
  if (!pattern.test(html)) {
    throw new Error(`prerender: tag not found: ${pattern}`)
  }
  return html.replace(pattern, replacement)
}

/**
 * Writes the route's static markup into the shell's `#root`.
 *
 * The replacement is a function, not a string: the markup contains `$`
 * characters and a string replacement would read them as patterns.
 */
function injectMarkup(html, markup) {
  const pattern = /<div id="root">\s*<\/div>/
  if (!pattern.test(html)) {
    throw new Error('prerender: the shell has no empty #root to fill')
  }
  return html.replace(pattern, () => `<div id="root">${markup}</div>`)
}

function renderRoute(html, route) {
  const title = escapeAttribute(route.title)
  const description = escapeAttribute(route.description)
  const url = `https://trialscope.noblechicken.me${route.path}`
  let out = html
  out = replaceTag(out, /<title>.*?<\/title>/s, `<title>${title}</title>`)
  out = replaceTag(
    out,
    /<meta\s+name="description"\s+content="[^"]*"\s*\/>/s,
    `<meta name="description" content="${description}" />`,
  )
  out = replaceTag(
    out,
    /<link\s+rel="canonical"\s+href="[^"]*"\s*\/>/s,
    `<link rel="canonical" href="${url}" />`,
  )
  out = replaceTag(
    out,
    /<meta\s+property="og:title"\s+content="[^"]*"\s*\/>/s,
    `<meta property="og:title" content="${title}" />`,
  )
  out = replaceTag(
    out,
    /<meta\s+property="og:description"\s+content="[^"]*"\s*\/>/s,
    `<meta property="og:description" content="${description}" />`,
  )
  out = replaceTag(
    out,
    /<meta\s+property="og:url"\s+content="[^"]*"\s*\/>/s,
    `<meta property="og:url" content="${url}" />`,
  )
  out = replaceTag(
    out,
    /<meta\s+name="twitter:title"\s+content="[^"]*"\s*\/>/s,
    `<meta name="twitter:title" content="${title}" />`,
  )
  out = replaceTag(
    out,
    /<meta\s+name="twitter:description"\s+content="[^"]*"\s*\/>/s,
    `<meta name="twitter:description" content="${description}" />`,
  )
  return out
}

const shell = readFileSync(join(dist, 'index.html'), 'utf8')

// The home page is the shell itself: its head is the one Vite emitted, and
// only its `#root` needs filling.
writeFileSync(
  join(dist, 'index.html'),
  injectMarkup(shell, renderStaticPage('/')),
)
console.log('prerender: filled index.html')

for (const [name, route] of Object.entries(routes)) {
  // `/` is the shell written above; a directory for it would only duplicate
  // the build output.
  if (route.path === '/') continue
  const outDir = join(dist, name)
  mkdirSync(outDir, { recursive: true })
  writeFileSync(
    join(outDir, 'index.html'),
    injectMarkup(renderRoute(shell, route), renderStaticPage(route.path)),
  )
  console.log(`prerender: wrote ${name}/index.html`)
}

// Unknown client routes get a not-found shell of their own: a self canonical
// and `noindex`, so a mistyped URL never presents the search page's identity
// or competes with a real page in search. The SPA still renders the view; the
// shell cannot name the path it is served for, so its body says "this address".
{
  const outDir = join(dist, '404')
  mkdirSync(outDir, { recursive: true })
  let notFound = renderRoute(shell, {
    path: '/404',
    title: 'Page not found - TrialScope',
    description:
      'That page does not exist. Search clinical trials or check a profile against trial eligibility instead.',
  })
  notFound = notFound.includes('<meta name="robots"')
    ? notFound.replace(
        /<meta\s+name="robots"\s+content="[^"]*"\s*\/>/,
        '<meta name="robots" content="noindex,follow" />',
      )
    : notFound.replace(
        '</head>',
        '  <meta name="robots" content="noindex,follow" />\n</head>',
      )
  writeFileSync(
    join(outDir, 'index.html'),
    injectMarkup(notFound, renderNotFoundPage()),
  )
  console.log('prerender: wrote 404/index.html')
}
