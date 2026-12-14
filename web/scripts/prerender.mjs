/**
 * Post-build static route shells for the indexable pages.
 *
 * Vite emits one `dist/index.html` with the site-wide head. Crawlers and social
 * unfurls of `/match`, `/about`, `/info` and `/glossary` should see the route's
 * own title, description, canonical and OG/Twitter tags before JavaScript runs.
 * This script copies the built shell, replaces only those tags, and writes
 * `dist/<route>/index.html`. The app bundle is unchanged; the SPA still takes
 * over on load.
 *
 * A route that is not preregistered here is served the SPA shell, whose
 * canonical points at `/` - which is why `/match` must stay in the list even
 * though the app itself would render it fine.
 *
 * The metadata lives in `src/lib/staticRoutes.json`, shared with `meta.ts`, so
 * the static and client-rendered values cannot drift.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const dist = join(root, 'dist')
const routes = JSON.parse(
  readFileSync(join(root, 'src', 'lib', 'staticRoutes.json'), 'utf8'),
)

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
for (const [name, route] of Object.entries(routes)) {
  // `/` is the shell itself; writing a shell for it would only rewrite the
  // build output in place. The home page's head is the one Vite emitted.
  if (route.path === '/') continue
  const outDir = join(dist, name)
  mkdirSync(outDir, { recursive: true })
  writeFileSync(join(outDir, 'index.html'), renderRoute(shell, route))
  console.log(`prerender: wrote ${name}/index.html`)
}

// Unknown client routes get a not-found shell of their own: a self canonical
// and `noindex`, so a mistyped URL never presents the search page's identity
// or competes with a real page in search. The SPA still renders the view.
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
  writeFileSync(join(outDir, 'index.html'), notFound)
  console.log('prerender: wrote 404/index.html')
}
