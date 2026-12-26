import { away as de } from "./locales/de.json"
import { away as en } from "./locales/en.json"

/** The one page that shows while the server is away for a moment. It tries again by itself, also without scripts. */
const TEXTS: Record<string, typeof en> = { en, de }
const LONGEST_WAIT = 8_000
const RETRY_SECONDS = 5

type Fetching = Event & { request: Request; respondWith(reply: Promise<Response>): void }
type Lasting = Event & { waitUntil(work: Promise<unknown>): void }
const worker = globalThis as unknown as { skipWaiting(): Promise<void>; clients: { claim(): Promise<void> }; addEventListener(type: "install" | "activate", listener: (event: Lasting) => void): void; addEventListener(type: "fetch", listener: (event: Fetching) => void): void }

export function awayPage(languages: readonly string[]) {
  const lang = languages.map((tag) => tag.split("-")[0].toLowerCase()).find((tag) => Object.hasOwn(TEXTS, tag)) ?? "en"
  const { title, text } = TEXTS[lang]
  return `<!doctype html>
<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="refresh" content="${RETRY_SECONDS}"><title>Trinday</title>
<style>
body { margin: 0; min-height: 100dvh; display: grid; place-content: center; justify-items: center; padding: 24px; box-sizing: border-box; background: #fff; color: #1b1f24; font: 15px/1.6 "Hanken Grotesk", system-ui, sans-serif; text-align: center }
svg { width: 72px; margin-bottom: 20px }
h1 { margin: 0; font-size: 22px; line-height: 1.3; letter-spacing: -.01em; text-wrap: balance }
p { margin: 8px 0 0; max-width: 40ch; color: #5c636c; text-wrap: pretty }
@media (prefers-reduced-motion: no-preference) {
  rect { animation: wait 2.5s ease-in-out infinite }
  rect:nth-child(2) { animation-delay: .2s } rect:nth-child(3) { animation-delay: .4s }
  @keyframes wait { 50% { opacity: .35 } }
}
</style></head>
<body><svg viewBox="90 122 332 268" aria-hidden="true"><rect x="100" y="132" width="192" height="72" rx="24" fill="#1b1f24"/><rect x="164" y="220" width="248" height="72" rx="24" fill="#c8410b"/><rect x="100" y="308" width="136" height="72" rx="24" fill="#1b1f24"/></svg>
<h1>${title}</h1><p>${text}</p></body></html>`
}

const away = () => new Response(awayPage(navigator.languages), {
  status: 503,
  headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'" },
})

worker.addEventListener("install", (event) => event.waitUntil(worker.skipWaiting()))
worker.addEventListener("activate", (event) => event.waitUntil(worker.clients.claim()))
worker.addEventListener("fetch", (event) => {
  const { request } = event
  // Signing in happens once for each address, so it is never tried again. Everything but whole pages is left alone.
  if (request.mode !== "navigate" || request.method !== "GET" || /^\/(auth|api)\//.test(new URL(request.url).pathname)) return
  // A server that restarts does not even refuse, so nobody waits for the browser to give up.
  event.respondWith(Promise.race([fetch(request).catch(away), new Promise<Response>((done) => setTimeout(() => done(away()), LONGEST_WAIT))]))
})
