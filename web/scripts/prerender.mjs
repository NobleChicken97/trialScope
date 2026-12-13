/**
 * Post-build static route shells for the two indexable pages.
 *
 * Vite emits one `dist/index.html` with the site-wide head. Crawlers and social
 * unfurls of `/about` and `/glossary` should see the route's own title,
 * description, canonical and OG/Twitter tags before JavaScript runs. This
 * script copies the built shell, replaces only those tags, and writes
 * `dist/<route>/index.html`. The app bundle is unchanged; the SPA still takes
 * over on load.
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
  const outDir = join(dist, name)
  mkdirSync(outDir, { recursive: true })
  writeFileSync(join(outDir, 'index.html'), renderRoute(shell, route))
  console.log(`prerender: wrote ${name}/index.html`)
}
