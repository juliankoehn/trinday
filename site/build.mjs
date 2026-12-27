// Puts the pages together: node site/build.mjs writes site/dist. No packages needed.
import { createHash } from "node:crypto"
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { pages } from "./src/pages.mjs"
import { APP, CODE, LINUX, NEW, PRICES, logo } from "./src/parts.mjs"
import { HEIGHT, WIDTH, headline } from "./src/preview.mjs"

const at = (path) => new URL(path, import.meta.url)
const read = (path) => readFileSync(at(path), "utf8")
const SITE = "https://trinday.com"
const NAV = ["sync", "booking", "teams", "open", "prices"]
/** What people search for. Only the footer leads there. */
const USES = ["freelancer", "consultant", "family", "outlook", "calendly"]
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

// A picture is drawn once and kept, so it could still show an old headline.
const drawn = JSON.parse(read("src/previews.json"))

// Files change their address with their content, so nobody sees an old one.
const stamp = (file) => `/${file}?${createHash("sha256").update(readFileSync(at(`src/assets/${file}`))).digest("hex").slice(0, 8)}`

/** What the picture of a page shows when somebody shares it. Pages without their own use the one of the start page. */
const preview = (lang, t, { key, unlisted }) => {
  const shown = unlisted ? "home" : key, name = `${lang}-${shown}`, alt = headline(t, shown)
  if (drawn[name] !== alt) throw new Error(`The preview ${name} is missing or old: run node site/previews.mjs`)
  return `<meta property="og:image" content="${SITE}${stamp(`previews/${name}.png`)}">
<meta property="og:image:type" content="image/png">
<meta property="og:image:width" content="${WIDTH}">
<meta property="og:image:height" content="${HEIGHT}">
<meta property="og:image:alt" content="Trinday: ${alt}">
<meta name="twitter:card" content="summary_large_image">`
}

/** What search engines should know about us. The offer is only what people can really get today. */
const facts = (lang, t, { key, text }) => {
  if (key !== "home" && key !== "prices") return ""
  const us = { "@type": "Organization", "@id": `${SITE}/#trinday`, name: "Trinday", url: `${SITE}/`, logo: `${SITE}/icon-512.png`, email: "hallo@trinday.com", sameAs: [CODE] }
  const site = { "@type": "WebSite", "@id": `${SITE}/#website`, name: "Trinday", url: `${SITE}/`, inLanguage: languages.map((other) => other.lang), publisher: { "@id": us["@id"] } }
  const app = { "@type": "WebApplication", "@id": `${SITE}/#app`, name: "Trinday", url: APP, description: t.pages.home.description, inLanguage: lang, applicationCategory: "BusinessApplication", operatingSystem: "Web, macOS, Linux", license: `${CODE}/blob/main/LICENSE`, offers: t.prices.plans.map(([name], nth) => ({ "@type": "Offer", name, price: PRICES[nth][0], priceCurrency: "EUR" })), publisher: { "@id": us["@id"] } }
  return `<script type="application/ld+json">${JSON.stringify({ "@context": "https://schema.org", "@graph": [us, site, app] }).replaceAll("<", "\\u003c")}</script>\n`
}

const layout = (lang, t, page) => {
  const { key, path, title, text, body, unlisted } = page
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
${key === "lost" ? "" : `<link rel="canonical" href="${SITE}${path}">
${languages.map((other) => `<link rel="alternate" hreflang="${other.lang}" href="${SITE}${other.t.pages[key].path}">`).join("\n")}
<link rel="alternate" hreflang="x-default" href="${SITE}${languages.find((other) => other.lang === FALLBACK).t.pages[key].path}">
`}<meta property="og:title" content="${title}">
<meta property="og:description" content="${text}">
<meta property="og:url" content="${SITE}${path}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Trinday">
<meta property="og:locale" content="${t.locale}">
${languages.filter((other) => other.lang !== lang).map((other) => `<meta property="og:locale:alternate" content="${other.t.locale}">`).join("\n")}
${preview(lang, t, page)}
${unlisted ? '<meta name="robots" content="noindex">\n' : ""}<link rel="icon" href="/favicon.ico" sizes="48x48">
<link rel="icon" type="image/svg+xml" sizes="any" href="/icon.svg">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="preload" href="/hanken-grotesk-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${stamp("style.css")}">
<script type="application/json" id="texts">${JSON.stringify(t.script).replaceAll("<", "\\u003c")}</script>
${facts(lang, t, page)}<script type="module" src="${stamp("main.js")}"></script>
</head>
<body>
<header class="top"><div class="wrap">${brand}
<nav aria-label="${t.menu}">${NAV.map(link).join("")}</nav>
<details class="tongue"><summary aria-label="${t.languages}">${lang.toUpperCase()}</summary><div>${others}</div></details><a class="in" href="${APP}">${t.signIn}</a><a class="btn main" href="${NEW}">${t.start}</a>
<button class="burger" type="button" aria-label="${t.burger}" aria-expanded="false"><svg width="20" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true"><path d="M2.500 5h11M2.500 11h11"/></svg></button></div></header>
<main>${body}</main>
<footer><div class="wrap"><div>${brand}<p>${t.about}</p></div>
<div><strong>${t.product}</strong>${NAV.filter((page) => page !== "open").map(link).join("")}<a href="${LINUX}">${t.linux}</a></div>
<div><strong>${t.uses}</strong>${USES.map(link).join("")}</div>
<div><strong>${t.openly}</strong>${link("open")}<a href="${CODE}">GitHub</a><a href="${CODE}/releases">${t.news}</a><a href="${CODE}/issues">${t.bugs}</a></div>
<div><strong>${t.legally}</strong>${link("imprint")}${link("terms")}${link("privacy")}${link("security")}${link("approval")}${link("processors")}</div>
<div class="tongues"><strong>${t.languages}</strong>${others}</div></div></footer>
</body>
</html>
`
}

rmSync(at("dist"), { recursive: true, force: true })
cpSync(at("src/assets"), at("dist"), { recursive: true })
const made = languages.flatMap(({ lang, t }) => pages(t, lang).map((page) => ({ ...page, html: layout(lang, t, page) })))
for (const { path, html } of made) {
  const file = path.endsWith("/") ? `${path}index.html` : path
  mkdirSync(at(`dist${file}/..`), { recursive: true })
  writeFileSync(at(`dist${file}`), html)
}
// Whoever follows a wrong address stays in their language.
for (const { t } of languages) writeFileSync(at(`dist${t.pages.home.path}.htaccess`), `ErrorDocument 404 ${t.pages.lost.path}\n`)
writeFileSync(at("dist/sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${made.filter(({ unlisted }) => !unlisted).map(({ path }) => `<url><loc>${SITE}${path}</loc></url>`).join("")}</urlset>\n`)
writeFileSync(at("dist/robots.txt"), `User-agent: *\nAllow: /\nSitemap: ${SITE}/sitemap.xml\n`)
// Where to report a hole, for people and programs that look for it (RFC 9116). It has to be renewed every year.
mkdirSync(at("dist/.well-known"), { recursive: true })
writeFileSync(at("dist/.well-known/security.txt"), `Contact: mailto:hallo@trinday.com\nExpires: 2027-12-01T00:00:00Z\nPreferred-Languages: de, en\nCanonical: ${SITE}/.well-known/security.txt\nPolicy: ${SITE}${languages.find((other) => other.lang === FALLBACK).t.pages.security.path}\n`)
console.log(`${made.length} pages in ${languages.length} languages`)
