// Puts the pages together: node site/build.mjs writes site/dist. No packages needed.
import { createHash } from "node:crypto"
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { pages } from "./src/pages.mjs"
import { APP, CODE, LINUX, logo } from "./src/parts.mjs"

const at = (path) => new URL(path, import.meta.url)
const read = (path) => readFileSync(at(path), "utf8")
const SITE = "https://trinday.com"
const NAV = ["sync", "booking", "teams", "open", "prices"]
/** What people search for. Only the footer leads there. */
const USES = ["family", "outlook", "calendly"]
/** For everyone whose language is missing. */
const FALLBACK = "en"

// Adding a language is adding its file.
const languages = readdirSync(at("src/texts")).sort().map((file) => ({ lang: file.replace(".json", ""), t: JSON.parse(read(`src/texts/${file}`)) }))

/** Where the shapes of two languages differ: a text that is missing, too many or of another kind. */
const differences = (a, b, path = "") => {
  if (typeof a !== typeof b || Array.isArray(a) !== Array.isArray(b)) return [path]
  if (typeof a !== "object") return b.trim() ? [] : [path]
  return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((key) => differences(a[key], b[key], `${path}/${key}`))
}
for (const { lang, t } of languages) {
  const wrong = differences(languages[0].t, t)
  if (wrong.length) throw new Error(`${lang}.json differs from ${languages[0].lang}.json at ${wrong.join(", ")}`)
}

// Files change their address with their content, so nobody sees an old one.
const stamp = (file) => `/${file}?${createHash("sha256").update(read(`src/assets/${file}`)).digest("hex").slice(0, 8)}`

const layout = (lang, t, { key, path, title, text, body, unlisted }) => {
  const others = languages.map((other) => `<a href="${other.t.pages[key].path}" lang="${other.lang}" hreflang="${other.lang}"${other.lang === lang ? ' aria-current="true"' : ""}>${other.t.name}</a>`).join("")
  const link = (page) => `<a href="${t.pages[page].path}"${page === key ? ' aria-current="page"' : ""}>${t.menuNames[page]}</a>`
  const brand = `<a class="brand" href="${t.pages.home.path}">${logo}Trinday</a>`
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${text}">
<link rel="canonical" href="${SITE}${path}">
${languages.map((other) => `<link rel="alternate" hreflang="${other.lang}" href="${SITE}${other.t.pages[key].path}">`).join("\n")}
<link rel="alternate" hreflang="x-default" href="${SITE}${languages.find((other) => other.lang === FALLBACK).t.pages[key].path}">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${text}">
<meta property="og:url" content="${SITE}${path}">
<meta property="og:type" content="website">
${unlisted ? '<meta name="robots" content="noindex">\n' : ""}<link rel="icon" type="image/svg+xml" href="/icon.svg">
<link rel="preload" href="/hanken-grotesk-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${stamp("style.css")}">
<script type="application/json" id="texts">${JSON.stringify(t.script).replaceAll("<", "\\u003c")}</script>
<script type="module" src="${stamp("main.js")}"></script>
</head>
<body>
<header class="top"><div class="wrap">${brand}
<nav aria-label="${t.menu}">${NAV.map(link).join("")}</nav>
<details class="tongue"><summary aria-label="${t.languages}">${lang.toUpperCase()}</summary><div>${others}</div></details><a class="in" href="${APP}">${t.signIn}</a><a class="btn main" href="${APP}">${t.start}</a>
<button class="burger" type="button" aria-label="${t.burger}" aria-expanded="false"><svg width="20" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true"><path d="M2.500 5h11M2.500 11h11"/></svg></button></div></header>
<main>${body}</main>
<footer><div class="wrap"><div>${brand}<p>${t.about}</p></div>
<div><strong>${t.product}</strong>${NAV.filter((page) => page !== "open").map(link).join("")}<a href="${LINUX}">${t.linux}</a></div>
<div><strong>${t.uses}</strong>${USES.map(link).join("")}</div>
<div><strong>${t.openly}</strong>${link("open")}<a href="${CODE}">GitHub</a><a href="${CODE}/releases">${t.news}</a><a href="${CODE}/issues">${t.bugs}</a></div>
<div><strong>${t.legally}</strong>${link("imprint")}${link("privacy")}${link("security")}${link("processors")}</div>
<div class="tongues"><strong>${t.languages}</strong>${others}</div></div></footer>
</body>
</html>
`
}

rmSync(at("dist"), { recursive: true, force: true })
cpSync(at("src/assets"), at("dist"), { recursive: true })
const made = languages.flatMap(({ lang, t }) => pages(t, lang).map((page) => ({ ...page, html: layout(lang, t, page) })))
for (const { path, html } of made) {
  mkdirSync(at(`dist${path}`), { recursive: true })
  writeFileSync(at(`dist${path}index.html`), html)
}
writeFileSync(at("dist/sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${made.filter(({ unlisted }) => !unlisted).map(({ path }) => `<url><loc>${SITE}${path}</loc></url>`).join("")}</urlset>\n`)
writeFileSync(at("dist/robots.txt"), `User-agent: *\nAllow: /\nSitemap: ${SITE}/sitemap.xml\n`)
// Where to report a hole, for people and programs that look for it (RFC 9116). It has to be renewed every year.
mkdirSync(at("dist/.well-known"), { recursive: true })
writeFileSync(at("dist/.well-known/security.txt"), `Contact: mailto:hallo@trinday.com\nExpires: 2027-12-01T00:00:00Z\nPreferred-Languages: de, en\nCanonical: ${SITE}/.well-known/security.txt\nPolicy: ${SITE}${languages.find((other) => other.lang === FALLBACK).t.pages.security.path}\n`)
console.log(`${made.length} pages in ${languages.length} languages`)
