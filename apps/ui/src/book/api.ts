import type { Choices, Companion, Shown, Ticket, Visitor } from "../booking/api"
import type { Brand } from "./Card"

export type Range = { from: string; to: string }
export type Free = { name: string; brand?: Brand; offer: Shown; slots: string[]; /** What the place means for the times. */ reach?: "fine" | "unasked" | "unknown" | "far"; /** None of the team can be booked. */ nobody?: boolean; /** Where it says what happens to what they fill in, by language. */ privacy?: Record<string, string> }
/** One of the places, and the address when the visitor says where. */
export type Where = { place?: string; detail?: string }
export type PublicApi = {
  page(handle: string): Promise<{ name: string; brand?: Brand; offers: Shown[] }>
  free(handle: string, slug: string, range: Range, /** Another length than the usual one. */ minutes?: number, where?: Where): Promise<Free>
  book(handle: string, slug: string, start: string, visitor: Visitor, choices: Choices, /** Made up here, so that asking twice books once. */ key: string): Promise<{ key: string; ticket: Ticket }>
  show(key: string): Promise<Ticket>
  slots(key: string, range: Range): Promise<string[]>
  move(key: string, start: string): Promise<Ticket>
  cancel(key: string, reason: string): Promise<Ticket>
  /** Who else comes along from now on. */
  bring(key: string, companions: Companion[]): Promise<Ticket>
}
export type Trouble = "notFound" | "taken" | "refused" | "tooMany" | "invalid" | "unreachable"
export class PublicError extends Error {
  constructor(readonly kind: Trouble) {
    super(kind)
  }
}
const TROUBLES: Record<number, Trouble> = { 404: "notFound", 409: "taken", 403: "refused", 422: "invalid", 429: "tooMany" }

async function call<T>(address: string, body?: object): Promise<T> {
  const response = await fetch(address, { method: body ? "POST" : "GET", body: body && JSON.stringify(body), headers: { "content-type": "application/json" }, signal: AbortSignal.timeout(15_000) }).catch(() => undefined)
  if (response?.ok) return response.json()
  throw new PublicError((response && TROUBLES[response.status]) ?? "unreachable")
}

/** The server only names the pictures, so that each new one has an address of its own. */
export function brandOf(handle: string, brand?: Brand, site = ""): Brand | undefined {
  const picture = (name: "logo" | "cover") => (brand?.[name] && handle ? `${site}/api/looks/${encodeURIComponent(handle)}/${name}?${brand[name]}` : null)
  return brand && { ...brand, logo: picture("logo"), cover: picture("cover") }
}

/** `site` is where our server is, when that is not where the page comes from. */
export function publicApi(site = ""): PublicApi {
  const at = (handle: string, slug = "") => `${site}/api/pages/${encodeURIComponent(handle)}${slug && `/${encodeURIComponent(slug)}`}`
  const wish = <T>(key: string, wish: object) => call<T>(`${site}/api/booking`, { key, wish })
  return {
    page: (handle) => call(at(handle)),
    // An address must not be part of ours, because those end up in logs.
    free: (handle, slug, range, minutes, where) => where ? call(`${at(handle, slug)}/times`, { ...range, minutes, ...where }) : call(`${at(handle, slug)}?${new URLSearchParams({ ...range, ...(minutes && { minutes: String(minutes) }) })}`),
    book: (handle, slug, start, visitor, choices, key) => call(at(handle, slug), { start, visitor, choices, key }),
    show: (key) => wish(key, { action: "show" }),
    slots: async (key, range) => (await wish<{ slots: string[] }>(key, { action: "slots", ...range })).slots,
    move: (key, start) => wish(key, { action: "move", start }),
    cancel: (key, reason) => wish(key, { action: "cancel", reason }),
    bring: (key, companions) => wish(key, { action: "bring", companions }),
  }
}
