import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { awayPage } from "../src/away"
import de from "../src/locales/de.json"
import en from "../src/locales/en.json"

beforeEach(() => void vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})
/** What the browser gets for an address, or nothing when it is left alone. */
function visit(path: string, { mode = "navigate", method = "GET" } = {}) {
  let reply: Promise<Response> | undefined
  const event = Object.assign(new Event("fetch"), { request: { url: `https://app.example.com${path}`, mode, method }, respondWith: (one: Promise<Response>) => void (reply = one) })
  globalThis.dispatchEvent(event)
  return reply
}

test("it speaks the language of the browser and tries again by itself", () => {
  expect(awayPage(["fr", "de-AT", "en"])).toContain(de.away.title)
  expect(awayPage(["fr"])).toContain(en.away.title)
  expect(awayPage([])).toMatch(/http-equiv="refresh" content="5"/)
})

test("a page of ours stands in only while the server is away", async () => {
  const fetching = vi.fn(async () => new Response("the app"))
  vi.stubGlobal("fetch", fetching)
  expect(await (await visit("/week"))!.text()).toBe("the app")
  fetching.mockRejectedValueOnce(new TypeError("Failed to fetch"))
  const away = (await visit("/week"))!
  expect([away.status, away.headers.get("cache-control")]).toEqual([503, "no-store"])
  expect(await away.text()).toContain("<h1>")
})

test("a server that does not even refuse is not waited for", async () => {
  vi.stubGlobal("fetch", () => new Promise(() => {}))
  const reply = visit("/week")!
  await vi.advanceTimersByTimeAsync(8_000)
  expect((await reply).status).toBe(503)
})

test("signing in, the API and parts of a page are left alone", () => {
  expect([visit("/auth/callback?code=1"), visit("/api/session"), visit("/assets/a.js", { mode: "cors" }), visit("/week", { method: "POST" })]).toEqual([undefined, undefined, undefined, undefined])
})
