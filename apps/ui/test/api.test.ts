import { afterEach, expect, test, vi } from "vitest"
import { api, LANGUAGE_CHOSEN, type ApiError } from "../src/api"

afterEach(() => vi.unstubAllGlobals())

const answer = (status: number, body: string) => vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status })))
const kind = () => api.snapshot("w").then(() => "ok", (reason: ApiError) => reason.kind)

test("the server hears the language, and that it was picked only until it knows", async () => {
  const asked = () => new URL(vi.mocked(fetch).mock.lastCall![0] as string, "http://x").searchParams
  localStorage.setItem(LANGUAGE_CHOSEN, "true")
  answer(502, "")
  await api.session("w").catch(() => {})
  expect(Object.fromEntries(asked())).toEqual({ workspace: "w", lang: navigator.language, chosen: "true" })
  answer(200, '{"workspaceId":"w"}')
  await api.session()
  expect(Object.fromEntries(asked())).toEqual({ lang: navigator.language, chosen: "true" })
  await api.session()
  expect(Object.fromEntries(asked())).toEqual({ lang: navigator.language })
})

test("only our own server can refuse something, not a proxy in front of it", async () => {
  for (const status of [401, 403, 404, 410, 502, 503]) {
    answer(status, "<html>Bad Gateway</html>")
    expect(await kind()).toBe("unavailable")
    answer(status, "")
    expect(await kind()).toBe("unavailable")
  }
  answer(502, '{"error":"provider"}')
  expect(await kind()).toBe("provider")
  answer(410, '{"error":"erased"}')
  expect(await kind()).toBe("erased")
  // The desktop app itself answers this way when nobody is signed in.
  answer(401, '{"error":"unauthenticated"}')
  expect(await kind()).toBe("unauthenticated")
  answer(429, '{"error":"tooMany"}')
  expect(await kind()).toBe("tooMany")
})
