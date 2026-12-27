import type { Free, Range, Where } from "./book/api"
import type { Brand } from "./book/Card"
import type { BookingCommand, Offer, Setup } from "./booking/api"
import type { Shared, Takers, Team, TeamBookingCommand, TeamCommand, TeamSetup, TeamView } from "./booking/team"
import type { CalendarEvent } from "./core"
import { locale } from "./i18n"
import { tauri, webAccount } from "./shell"

export type Calendar = {
  id: string; name: string; color: string; visible: boolean; version: number
  /** For new events in it; empty leaves it to the settings. The three are missing in calendars kept by an older version. */
  reminders?: number[] | null
  allDayReminders?: number[] | null
  /** Numbers from 1 to 9 it can be shown with. */
  sets?: number[]
  /** The account somewhere else it belongs to. Only the server sets this and the next three. */
  connection?: string | null
  readOnly?: boolean
  /** Other people see it too. */
  shared?: boolean
  /** `false` where its provider makes no video calls. */
  calls?: boolean
}
/** An account at another provider. */
export type Connection = {
  id: string; provider: string; account: string
  /** Its address, for providers that everyone can run. */
  server?: string
  state: "new" | "ready" | "signIn" | "unavailable"
  /** Seconds since 1970. */
  syncedAt: number | null
  /** Events with changes the provider did not accept. */
  refused: string[]
  /** How many events the app cannot show. */
  unreadable: number
  /** All that the account has, also those the user does not want here. Missing from an older server. */
  calendars?: { id: string; name: string; shared: boolean; chosen: boolean }[]
}
/** How to reach an account. Only providers that everyone can run have a `server`. */
export type Login = { provider: string; server?: string; account: string; password: string }
/** The events of `sources` show up as busy in `target`, and nothing else about them. */
export type Mirror = { target: string; sources: string[]; /** Those whose titles come along. Missing in what an older version kept. */ titled?: string[]; /** The colours of the copies by source, where one was chosen. */ colors?: Record<string, string>; /** How many copies the provider did not accept. */ refused: number }
export type ConnectionCommand = { action: "sync" } | { action: "discard"; event: string } | { action: "choose"; calendar: string; chosen: boolean } | { action: "propose"; event: string; original: string | null; start: string; end: string }
/** The last three only come with the whole snapshot. */
export type Snapshot = { calendars: Calendar[]; events: CalendarEvent[]; connections?: Connection[]; mirrors?: Mirror[]; /** Bookings that wait for the user. */ requests?: number }
type Batch<T> = { upsert: T[]; delete: { id: string; version: number }[] }
export type ChangeRequest = { id: string; calendars: Batch<Calendar>; events: Batch<CalendarEvent> }

/** `unavailable` and `provider` may work later; every other kind will fail again. `erased`: the account was deleted. The last two are about connected accounts. `left`: copies are still at the provider. */
export type Failure = "refused" | "provider" | "unavailable" | "unauthenticated" | "erased" | "notFound" | "stale" | "invalid" | "left" | "tooMany" | "plan"
export class ApiError extends Error {
  constructor(readonly kind: Failure) {
    super(kind)
  }
}

/** What the user may use. Without a `plan` this server has none, and everything is free. A limit of null is none. */
export type Included = { plan: "personal" | "pro" | "team" | null; set: { buffers: boolean; travel: boolean; questions: boolean; teams: boolean; brand: boolean; syncedCalendars: number | null; offers: number | null }; /** When only the free plan is left. */ until: string | null; paused: Paused; /** What does, or would, with the free plan. */ pausing: Paused; /** The active booking types that need no plan. */ fits: string[] }
/** With the pictures in it. */
export type OwnBrand = Brand & { /** Whether guests see it with the plan of today. */ included: boolean }
export type BrandCommand = { action: "style"; color: string | null; plain: boolean } | { action: "picture"; picture: "logo" | "cover"; /** In base64. Without one it goes. */ image: string | null }
export type Paused = { offers: string[]; copies: { source: string; target: string }[] }
/** What goes on without a plan. */
export type PlanChoice = { action: "keepOffer"; id: string } | { action: "keepCopy"; source: string; target: string }

export type Bought = { interval: "month" | "year"; seats: number; until: string; ending: boolean; failed: boolean }
/** What someone, or a team, pays for. Prices are in cents without VAT, for each person. */
export type Opened = { workspaceId: string; /** Where the privacy policy is, by language. */ privacy?: Record<string, string>; /** Where administrators let their organisation connect, by provider. */ approvals?: Record<string, string> }
export type Billing = { /** What can be bought here. */ offer: "pro" | "team"; plan: "personal" | "pro" | "team"; /** For free, by the owner of the server. */ given: boolean; trial: string | null; trialOver: boolean; canTry: boolean; sells: boolean; /** Links to what applies to a purchase, by language. */ terms?: Record<string, string>; price: { month: number; year: number }; people: number; bought: Bought | null; /** Also of a plan that has ended. */ invoices: boolean; /** Where to go on. */ url?: string }
export type BillingCommand =
  | { action: "try" | "manage" | "cancel" | "resume" | "refresh" }
  | { action: "buy"; interval: "month" | "year"; business: boolean; address: { company: string; street: string; postcode: string; city: string; email: string } }

/** What became of the sign-in at the provider when the account was deleted. */
export type SignInLeft = "deleted" | "pending" | "kept"

export const RIGHTS = ["read", "events", "setup"] as const
export type Right = (typeof RIGHTS)[number]
/** A program with an AI that the user let in. */
export type Assistant = { id: string; name: string; /** Where its answer went. */ host: string; rights: Right[]; createdAt: string; usedAt: string | null }
export type Assistants = { /** What to point such a program at. Some servers let none in. */ url: string | null; assistants: Assistant[] }
/** What a program that wants in came with. */
export type AssistantRequest = Record<string, string>
export type Asking = { name: string; host: string; rights: Right[]; /** Where to go without letting it in. */ deny: string }

export type Api = {
  /** Who is signed in, known without the server. Nothing where that cannot be told. */
  account?(): Promise<string | null>
  /** `known` is the workspace this device has something of. */
  session(known?: string): Promise<Opened>
  snapshot(workspace: string): Promise<Snapshot>
  change(workspace: string, request: ChangeRequest): Promise<Snapshot>
  /** Connects a calendar account, or gives one that is connected new credentials. */
  connect(workspace: string, login: Login & { tz: string }): Promise<unknown>
  command(workspace: string, connection: string, command: ConnectionCommand): Promise<unknown>
  /** Removes its calendars here, not at the provider. Only copies go there too; `anyway` accepts that some stay. */
  disconnect(workspace: string, connection: string, anyway: boolean): Promise<unknown>
  /** Without sources nothing is copied to the calendar any more. */
  mirror(workspace: string, target: string, sources: string[], titled: string[], colors: Record<string, string>): Promise<unknown>
  /** Without a choice it only reads. */
  included(workspace: string, choice?: PlanChoice): Promise<Included>
  /** Of the user, or of a team. Without a command it only reads. */
  billing(workspace: string, team?: string, command?: BillingCommand): Promise<Billing>
  /** Without a command it only reads. */
  booking(workspace: string, command?: BookingCommand): Promise<Setup>
  /** Of the user, or of a team. Without a command it only reads. */
  brand(workspace: string, team?: string, command?: BrandCommand): Promise<OwnBrand>
  /** The free times of a booking type that is not saved yet. */
  preview(workspace: string, offer: Offer, range: Range & Where & { minutes?: number }): Promise<Free>
  teams(workspace: string): Promise<Team[]>
  foundTeam(workspace: string, name: string, own: string): Promise<TeamView>
  /** Without a command it only reads. */
  team(workspace: string, team: string, command?: TeamCommand): Promise<TeamView>
  /** Who could take over these bookings of a team. */
  takers(workspace: string, team: string, of: string[]): Promise<Takers[]>
  /** The team an invitation is from. */
  invitation(workspace: string, key: string): Promise<{ team: string }>
  join(workspace: string, key: string, name: string): Promise<TeamView>
  teamBooking(workspace: string, team: string, command?: TeamBookingCommand): Promise<TeamSetup>
  teamPreview(workspace: string, team: string, shared: Shared, range: Range & Where & { minutes?: number }): Promise<Free>
  assistants(workspace: string): Promise<Assistants>
  /** Who asks for what. Fails with `invalid` when the request makes no sense. */
  describeAssistant(workspace: string, request: AssistantRequest): Promise<Asking>
  /** Lets it in. The browser has to go on to the `url`. */
  admitAssistant(workspace: string, request: AssistantRequest, rights: Right[]): Promise<{ url: string }>
  dismissAssistant(workspace: string, id: string): Promise<unknown>
  /** Deletes the account with everything in it. Fails with `left` when copies stay at a provider, unless `anyway`. */
  erase(workspace: string, anyway: boolean): Promise<{ signIn: SignInLeft }>
  /** Calls back with the id of each change anyone makes, and without one when changes may have been missed. */
  watch(workspace: string, onChange: (id?: string) => void): () => void
}

type Method = "GET" | "POST" | "DELETE"
type Reply = { status: number; body: string }

async function send(method: Method, path: string, body?: string, patience = 15_000): Promise<Reply> {
  if (tauri) return tauri.core.invoke("api", { method, path, body })
  const response = await fetch(path, { method, body, headers: { "content-type": "application/json" }, signal: AbortSignal.timeout(patience) })
  return { status: response.status, body: await response.text() }
}

const FAILURES: Record<number, Failure> = { 401: "unauthenticated", 402: "plan", 403: "refused", 404: "notFound", 409: "stale", 413: "invalid", 422: "invalid", 423: "left", 429: "tooMany", 502: "provider" }

async function call<T>(method: Method, path: string, body?: object, patience?: number): Promise<T> {
  let reply: Reply
  try {
    reply = await send(method, path, body && JSON.stringify(body), patience)
  } catch {
    throw new ApiError("unavailable")
  }
  if (reply.status === 200) return JSON.parse(reply.body)
  // While the server restarts a proxy answers in its place. That must neither refuse a waiting change nor drop everything.
  if (reply.status !== 413 && !reply.body.startsWith('{"error":')) throw new ApiError("unavailable")
  if (reply.status === 410 && reply.body.includes('"erased"')) throw new ApiError("erased")
  throw new ApiError(FAILURES[reply.status] ?? "unavailable")
}

export const post = <T>(path: string, body: object, patience?: number) => call<T>("POST", path, body, patience)

/** The server sends a sign of life every 20 seconds. */
const SILENCE_MS = 50_000

/** Passes on what the server sends, starting with an empty message, until the connection ends. */
async function listen(path: string, signal: AbortSignal, onMessage: (data: string) => void): Promise<void> {
  if (tauri) {
    const stop = await tauri.event.listen("live", ({ payload }) => onMessage(payload))
    signal.addEventListener("abort", stop)
    return tauri.core.invoke<void>("watch", { path }).finally(stop)
  }
  const source = new EventSource(path)
  let timer: ReturnType<typeof setTimeout> | undefined
  await new Promise<void>((resolve) => {
    // After standby or behind a proxy a dead connection can look open for ever.
    const alive = () => {
      clearTimeout(timer)
      timer = setTimeout(resolve, SILENCE_MS)
    }
    alive()
    source.onopen = () => {
      alive()
      onMessage("")
    }
    source.onmessage = ({ data }) => {
      alive()
      onMessage(data)
    }
    source.addEventListener("ping", alive)
    source.onerror = () => resolve()
    signal.addEventListener("abort", () => resolve())
  })
  clearTimeout(timer)
  source.close()
}

function watch(workspace: string, onChange: (id?: string) => void) {
  const stopped = new AbortController()
  const { signal } = stopped
  void (async () => {
    for (let failures = 0; !signal.aborted; failures++) {
      await listen(`/api/workspaces/${workspace}/live`, signal, (id) => {
        failures = 0
        if (!signal.aborted) onChange(id || undefined)
      }).catch((reason) => {
        if (reason === "signed out" && !signal.aborted) onChange()
      })
      await new Promise((resolve) => setTimeout(resolve, Math.min(1000 * 2 ** failures, 30_000)))
    }
  })()
  return () => stopped.abort()
}

/** Set when the user picks a language, until the server knows. */
export const LANGUAGE_CHOSEN = "languageChosen"

/** In a browser during development nobody signs in. */
const web = !tauri && !import.meta.env.DEV

export const api: Api = {
  account: tauri ? async () => (await tauri!.core.invoke<{ id: string | null } | null>("account"))?.id ?? null : web ? async () => (await webAccount())?.id ?? null : undefined,
  session: async (known) => {
    // The server writes into calendars in this language. It keeps the one it has, unless the user just picked another.
    const chosen = localStorage.getItem(LANGUAGE_CHOSEN)
    const query = new URLSearchParams({ ...(known && { workspace: known }), lang: locale, ...(chosen && { chosen: "true" }) })
    const session = await call<Opened>("GET", `/api/session?${query}`)
    if (chosen) localStorage.removeItem(LANGUAGE_CHOSEN)
    return session
  },
  snapshot: (workspace) => call("GET", `/api/workspaces/${workspace}/snapshot`),
  change: (workspace, request) => call("POST", `/api/workspaces/${workspace}/changes`, request),
  connect: (workspace, account) => call("POST", `/api/workspaces/${workspace}/connections`, account),
  command: (workspace, connection, command) => call("POST", `/api/workspaces/${workspace}/connections/${connection}`, command),
  disconnect: (workspace, connection, anyway) => call("DELETE", `/api/workspaces/${workspace}/connections/${connection}${anyway ? "?anyway=true" : ""}`),
  mirror: (workspace, target, sources, titled, colors) => call("POST", `/api/workspaces/${workspace}/mirrors/${target}`, { sources, titled, colors }),
  included: (workspace, choice) => call(choice ? "POST" : "GET", `/api/workspaces/${workspace}/plan`, choice),
  billing: (workspace, team, command) => call(command ? "POST" : "GET", `/api/workspaces/${workspace}/${team ? `teams/${team}/` : ""}billing`, command, /* The payment service is asked several times. */ command && 60_000),
  booking: (workspace, command) => call(command ? "POST" : "GET", `/api/workspaces/${workspace}/booking`, command),
  brand: (workspace, team, command) => call(command ? "POST" : "GET", `/api/workspaces/${workspace}/${team ? `teams/${team}/` : ""}booking/brand`, command, command && 60_000),
  preview: (workspace, offer, range) => call("POST", `/api/workspaces/${workspace}/booking/preview`, { offer, range }),
  teams: (workspace) => call("GET", `/api/workspaces/${workspace}/teams`),
  foundTeam: (workspace, name, own) => call("POST", `/api/workspaces/${workspace}/teams`, { name, own }),
  team: (workspace, team, command) => call(command ? "POST" : "GET", `/api/workspaces/${workspace}/teams/${team}`, command, /* Each booking takes a moment. */ command && "open" in command ? 120_000 : undefined),
  invitation: (workspace, key) => call("POST", `/api/workspaces/${workspace}/invitation`, { key }),
  join: (workspace, key, name) => call("POST", `/api/workspaces/${workspace}/invitation`, { key, name }),
  takers: (workspace, team, of) => call("POST", `/api/workspaces/${workspace}/teams/${team}/booking/takers`, { of }),
  teamBooking: (workspace, team, command) => call(command ? "POST" : "GET", `/api/workspaces/${workspace}/teams/${team}/booking`, command),
  teamPreview: (workspace, team, shared, range) => call("POST", `/api/workspaces/${workspace}/teams/${team}/booking/preview`, { shared, range }),
  assistants: (workspace) => call("GET", `/api/workspaces/${workspace}/assistants`),
  describeAssistant: (workspace, request) => call("POST", `/api/workspaces/${workspace}/assistants`, { action: "describe", request }),
  admitAssistant: (workspace, request, rights) => call("POST", `/api/workspaces/${workspace}/assistants`, { action: "admit", request, rights }),
  dismissAssistant: (workspace, id) => call("DELETE", `/api/workspaces/${workspace}/assistants/${id}`),
  erase: (workspace, anyway) => call("DELETE", `/api/workspaces/${workspace}/account${anyway ? "?anyway=true" : ""}`),
  watch,
}
