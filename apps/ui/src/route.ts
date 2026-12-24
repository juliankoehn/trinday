import { useEffect, useSyncExternalStore } from "react"
import { CATALOG } from "./catalog"
import type { View } from "./dates"

export const SECTIONS = ["general", "place", "events", "integrations", "mirrors", "keys", "account"] as const
export type Section = (typeof SECTIONS)[number]

export const BOOKING_TABS = ["offers", "list", "hours", "page"] as const
export type BookingTab = (typeof BOOKING_TABS)[number]
/** `item` is the id of what is being edited, or "new". */
export type BookingRoute = { area: "bookings"; tab: BookingTab; item?: string }

/** What an address shows. Without a `view` it is the last one, and without a `day` it is today. */
export type CalendarRoute = { area: "calendar"; view?: View; day?: string; /** Only for a number of days. */ count?: number }
export type Route = CalendarRoute | BookingRoute | { area: "settings"; section: Section; /** The one whose page is open. */ integration?: string }

const NAMES: Record<Exclude<View, "days">, string> = { day: "day", week: "week", two: "two-weeks", month: "month", agenda: "agenda" }

const isDay = (text?: string) => {
  if (!text || !/^(19|20|21)\d\d-\d\d-\d\d$/.test(text)) return false
  const at = new Date(`${text}T00:00:00Z`)
  return !Number.isNaN(at.getTime()) && at.toISOString().startsWith(text)
}

/** Anything unknown leads to the calendar. */
export function parse(path: string): Route {
  const [first, second, third] = path.split("/").filter(Boolean)
  if (first === "settings") {
    const section = SECTIONS.find((name) => name === second) ?? "general"
    const integration = section === "integrations" ? CATALOG.find(({ id }) => id === third)?.id : undefined
    return { area: "settings", section, ...(integration && { integration }) }
  }
  if (first === "bookings") {
    const tab = BOOKING_TABS.find((name) => name === second) ?? "offers"
    return { area: "bookings", tab, ...((tab === "offers" || tab === "hours") && third && { item: third }) }
  }
  const day = isDay(second) ? { day: second } : {}
  const count = Number(first?.match(/^([1-9])-days$/)?.[1])
  if (count) return { area: "calendar", view: "days", count, ...day }
  const view = (Object.keys(NAMES) as (keyof typeof NAMES)[]).find((name) => NAMES[name] === first)
  return view ? { area: "calendar", view, ...day } : { area: "calendar" }
}

export function pathOf(route: Route): string {
  if (route.area === "settings") return ["/settings", route.section, route.integration].filter(Boolean).join("/")
  if (route.area === "bookings") return ["/bookings", route.tab, route.item].filter(Boolean).join("/")
  if (!route.view) return "/"
  const name = route.view === "days" ? `${route.count ?? 3}-days` : NAMES[route.view]
  return `/${[name, route.day].filter(Boolean).join("/")}`
}

const listeners = new Set<() => void>()
const tell = () => listeners.forEach((listener) => listener())
/** Set while leaving would lose something. */
let guard: { path: string; ask: () => Promise<boolean> } | undefined

/** The browser has already gone, so it is brought back until the user has answered. */
function popped() {
  if (!guard || location.pathname === guard.path) return tell()
  const target = location.pathname
  history.pushState(null, "", guard.path)
  void guard.ask().then((leave) => leave && navigate(parse(target), true, true))
}
function subscribe(listener: () => void) {
  if (!listeners.size) addEventListener("popstate", popped)
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
    if (!listeners.size) removeEventListener("popstate", popped)
  }
}

/** Asks before the page is left while something is unsaved. */
export function useGuard(unsaved: boolean, ask: () => Promise<boolean>) {
  useEffect(() => {
    if (!unsaved) return
    const own = (guard = { path: location.pathname, ask })
    const closing = (event: Event) => event.preventDefault()
    addEventListener("beforeunload", closing)
    return () => {
      if (guard === own) guard = undefined
      removeEventListener("beforeunload", closing)
    }
  }, [unsaved])
}

export const usePath = () => useSyncExternalStore(subscribe, () => location.pathname)

/** `replace` for a step that the back button should skip, `sure` when nothing unsaved is left. */
export function navigate(route: Route, replace = false, sure = false) {
  const path = pathOf(route)
  if (path === location.pathname) return
  if (guard && !sure) return void guard.ask().then((leave) => leave && navigate(route, replace, true))
  history[replace ? "replaceState" : "pushState"](null, "", path)
  tell()
}
