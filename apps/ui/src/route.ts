import { useEffect, useSyncExternalStore } from "react"
import { flushSync } from "react-dom"
import { CATALOG } from "./catalog"
import type { View } from "./dates"

export const SECTIONS = ["general", "place", "events", "integrations", "mirrors", "keys", "plan", "account"] as const
export type Section = (typeof SECTIONS)[number]

export const BOOKING_TABS = ["offers", "list", "hours", "page", "look", "embed"] as const
export const TEAM_TABS = ["offers", "list", "people", "hours", "page", "look", "embed", "plan"] as const
export type BookingTab = (typeof TEAM_TABS)[number]
export const OFFER_SECTIONS = ["setup", "times", "form", "after", "limits"] as const
export type OfferSection = (typeof OFFER_SECTIONS)[number]
/** `item` is the id of what is being edited, or "new". */
export type BookingRoute = { area: "bookings"; /** The id of a team, or "new". Without one it is about the user alone. */ team?: string; tab: BookingTab; item?: string; /** Only for a booking type. */ section?: OfferSection }

/** What an address shows. Without a `view` it is the last one, and without a `day` it is today. */
export type CalendarRoute = { area: "calendar"; view?: View; day?: string; /** Only for a number of days. */ count?: number }
export type Route = CalendarRoute | BookingRoute | { area: "settings"; section: Section; /** The one whose page is open. */ integration?: string } | { /** Asks about a program with an AI, which sends people here. */ area: "connect" }

const NAMES: Record<Exclude<View, "days">, string> = { day: "day", week: "week", two: "two-weeks", month: "month", agenda: "agenda" }

const isDay = (text?: string) => {
  if (!text || !/^(19|20|21)\d\d-\d\d-\d\d$/.test(text)) return false
  const at = new Date(`${text}T00:00:00Z`)
  return !Number.isNaN(at.getTime()) && at.toISOString().startsWith(text)
}

/** Anything unknown leads to the calendar. */
export function parse(path: string): Route {
  const [first, ...rest] = path.split("/").filter(Boolean)
  const team = first === "bookings" && rest[0] === "team" ? rest[1] : undefined
  const [second, third, fourth] = team ? rest.slice(2) : rest
  if (path === "/connect") return { area: "connect" }
  if (first === "settings") {
    const section = SECTIONS.find((name) => name === second) ?? "general"
    const integration = section === "integrations" ? CATALOG.find(({ id }) => id === third)?.id : undefined
    return { area: "settings", section, ...(integration && { integration }) }
  }
  if (first === "bookings") {
    const tab = (team ? TEAM_TABS : BOOKING_TABS).find((name) => name === second) ?? "offers"
    const section = tab === "offers" && third ? OFFER_SECTIONS.find((name) => name === fourth && name !== "setup") : undefined
    return { area: "bookings", ...(team && { team }), tab, ...((tab === "offers" || tab === "hours") && third && { item: third }), ...(section && { section }) }
  }
  const day = isDay(second) ? { day: second } : {}
  const count = Number(first?.match(/^([1-9])-days$/)?.[1])
  if (count) return { area: "calendar", view: "days", count, ...day }
  const view = (Object.keys(NAMES) as (keyof typeof NAMES)[]).find((name) => NAMES[name] === first)
  return view ? { area: "calendar", view, ...day } : { area: "calendar" }
}

export function pathOf(route: Route): string {
  if (route.area === "settings") return ["/settings", route.section, route.integration].filter(Boolean).join("/")
  if (route.area === "bookings") return ["/bookings", route.team && `team/${route.team}`, route.tab, route.item, route.item && route.section !== "setup" && route.section].filter(Boolean).join("/")
  if (route.area === "connect") return "/connect"
  if (!route.view) return "/"
  const name = route.view === "days" ? `${route.count ?? 3}-days` : NAMES[route.view]
  return `/${[name, route.day].filter(Boolean).join("/")}`
}

const listeners = new Set<() => void>()
const tell = () => listeners.forEach((listener) => listener())
/** The address that is still on screen while the browser takes its picture of it. */
let held: string | undefined
/** Other days of the same view follow each other too fast to fade. */
const pageOf = (path: string) => pathOf({ ...parse(path), day: undefined } as Route)
/** Fades from the page at `from` to the one the address names now. */
function turn(from: string) {
  const still = !document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches
  if (still || pageOf(from) === pageOf(location.pathname)) return tell()
  held ??= from
  const fade = document.startViewTransition(() => {
    held = undefined
    flushSync(tell)
  })
  // The next one can come before this one is done.
  fade.ready.catch(() => {})
}
let last = ""
/** Set while leaving would lose something. */
let guard: { path: string; /** Its pages share what is unsaved. */ scope: string; ask: () => Promise<boolean> } | undefined
/** Whether nothing is lost there. */
function safe(path: string) {
  if (guard && path !== guard.scope && !path.startsWith(`${guard.scope}/`)) return false
  if (guard) guard.path = path
  return true
}

/** The browser has already gone, so it is brought back until the user has answered. */
function popped(event: PopStateEvent) {
  if (safe(location.pathname) || !guard) {
    const from = last
    last = location.pathname
    // Some browsers have shown a movement of their own.
    return event.hasUAVisualTransition ? tell() : turn(from)
  }
  const target = location.pathname
  history.pushState(null, "", guard.path)
  void guard.ask().then((leave) => leave && navigate(parse(target), true, true))
}
function subscribe(listener: () => void) {
  if (!listeners.size) {
    last = location.pathname
    addEventListener("popstate", popped)
  }
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
    if (!listeners.size) removeEventListener("popstate", popped)
  }
}

/** Asks before the page is left while something is unsaved. */
export function useGuard(unsaved: boolean, ask: () => Promise<boolean>, scope = location.pathname) {
  useEffect(() => {
    if (!unsaved) return
    const own = (guard = { path: location.pathname, scope, ask })
    const closing = (event: Event) => event.preventDefault()
    addEventListener("beforeunload", closing)
    return () => {
      if (guard === own) guard = undefined
      removeEventListener("beforeunload", closing)
    }
  }, [unsaved])
}

export const usePath = () => useSyncExternalStore(subscribe, () => held ?? location.pathname)

/** `replace` for a step that the back button should skip, `sure` when nothing unsaved is left. */
export function navigate(route: Route, replace = false, sure = false) {
  const path = pathOf(route)
  if (path === location.pathname) return
  if (!sure && !safe(path)) return void guard!.ask().then((leave) => leave && navigate(route, replace, true))
  const from = location.pathname
  history[replace ? "replaceState" : "pushState"](null, "", path)
  last = path
  if (replace) tell()
  else turn(from)
}
