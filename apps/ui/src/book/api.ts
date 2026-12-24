import type { Shown, Ticket, Visitor } from "../booking/api"

export type Range = { from: string; to: string }
export type PublicApi = {
  page(handle: string): Promise<{ name: string; offers: Shown[] }>
  free(handle: string, slug: string, range: Range): Promise<{ name: string; offer: Shown; slots: string[] }>
  book(handle: string, slug: string, start: string, visitor: Visitor, /** Made up here, so that asking twice books once. */ key: string): Promise<{ key: string; ticket: Ticket }>
  show(key: string): Promise<Ticket>
  slots(key: string, range: Range): Promise<string[]>
  move(key: string, start: string): Promise<Ticket>
  cancel(key: string, reason: string): Promise<Ticket>
}
export type Trouble = "notFound" | "taken" | "refused" | "tooMany" | "invalid" | "unreachable"
export class PublicError extends Error {
  constructor(readonly kind: Trouble) {
    super(kind)
  }
}
const TROUBLES: Record<number, Trouble> = { 404: "notFound", 409: "taken", 403: "refused", 422: "invalid", 429: "tooMany" }

async function call<T>(path: string, body?: object): Promise<T> {
  const response = await fetch(path, { method: body ? "POST" : "GET", body: body && JSON.stringify(body), headers: { "content-type": "application/json" }, signal: AbortSignal.timeout(15_000) }).catch(() => undefined)
  if (response?.ok) return response.json()
  throw new PublicError((response && TROUBLES[response.status]) ?? "unreachable")
}
const wish = <T>(key: string, wish: object) => call<T>("/api/booking", { key, wish })
const at = (handle: string, slug = "") => `/api/pages/${encodeURIComponent(handle)}${slug && `/${encodeURIComponent(slug)}`}`

export const publicApi: PublicApi = {
  page: (handle) => call(at(handle)),
  free: (handle, slug, range) => call(`${at(handle, slug)}?${new URLSearchParams(range)}`),
  book: (handle, slug, start, visitor, key) => call(at(handle, slug), { start, visitor, key }),
  show: (key) => wish(key, { action: "show" }),
  slots: async (key, range) => (await wish<{ slots: string[] }>(key, { action: "slots", ...range })).slots,
  move: (key, start) => wish(key, { action: "move", start }),
  cancel: (key, reason) => wish(key, { action: "cancel", reason }),
}
