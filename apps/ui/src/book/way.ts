import { createContext, type MouseEvent, useContext } from "react"

/** `address` is /b/<handle>, /b/<handle>/<type>, or /b#<secret> for a booking. What follows the # never reaches a server by itself. */
export type Step = { address: string; /** The chosen time. */ start?: string; minutes?: number; /** An earlier try had booked something else. */ other?: boolean }
/** How guests get from one step to the next: through the address of the page, or unseen inside the website of someone else. */
export type Way = {
  /** Where our pages are. Empty on them. */
  site: string
  /** Part of another website, which has its own title, headings and address. */
  inside?: boolean
  /** Only for one booking type, so there is no way to the others. */
  only?: boolean
  subscribe(listener: () => void): () => void
  /** Stays the same object as long as nothing moves. */
  now(): Step
  go(step: Step, replace?: boolean): void
  back(): void
}

const MOVES = ["popstate", "hashchange", "moved"]
let last: { text: string; step: Step } | undefined
export const pageWay: Way = {
  site: "",
  subscribe: (listener) => {
    for (const name of MOVES) addEventListener(name, listener)
    return () => MOVES.forEach((name) => removeEventListener(name, listener))
  },
  now: () => {
    const { start, minutes, other } = history.state ?? {}
    const step = { address: location.pathname + location.hash, start, minutes, other }
    const text = JSON.stringify(step)
    if (last?.text !== text) last = { text, step }
    return last.step
  },
  go: ({ address, ...state }, replace) => {
    history[replace ? "replaceState" : "pushState"](state, "", address)
    dispatchEvent(new Event("moved"))
  },
  back: () => history.back(),
}

/** `page` is a handle, or a handle and a booking type. */
export function insideWay(site: string, page: string): Way {
  const steps: Step[] = [{ address: `/b/${page}` }]
  const listeners = new Set<() => void>()
  const tell = () => listeners.forEach((listener) => listener())
  return {
    site, inside: true, only: page.includes("/"),
    subscribe: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    now: () => steps.at(-1)!,
    go: (step, replace) => {
      if (replace) steps.pop()
      steps.push(step)
      tell()
    },
    back: () => {
      if (steps.length > 1) steps.pop()
      tell()
    },
  }
}

const Context = createContext(pageWay)
export const WayProvider = Context.Provider
export const useWay = () => useContext(Context)

/** Opens a step here, and leaves new tabs to the browser. */
export const linkTo = (way: Way, address: string) => ({
  href: way.site + address,
  onClick: (event: MouseEvent) => {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return
    event.preventDefault()
    way.go({ address })
  },
})
