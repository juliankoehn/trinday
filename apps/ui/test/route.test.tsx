import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { App } from "../src/App"
import { t } from "../src/i18n"
import { navigate, parse, pathOf, type Route } from "../src/route"
import { returned, website } from "../src/shell"
import { FakeApi } from "./fake-api"

beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
})
const back = async () => {
  await act(async () => {
    history.back()
    await new Promise((resolve) => addEventListener("popstate", resolve, { once: true }))
  })
}

describe("addresses", () => {
  it.each<[string, Route]>([
    ["/", { area: "calendar" }],
    ["/week", { area: "calendar", view: "week" }],
    ["/two-weeks/2027-02-03", { area: "calendar", view: "two", day: "2027-02-03" }],
    ["/4-days/2027-02-03", { area: "calendar", view: "days", count: 4, day: "2027-02-03" }],
    ["/settings/general", { area: "settings", section: "general" }],
    ["/settings/integrations/icloud", { area: "settings", section: "integrations", integration: "icloud" }],
  ])("%s means the same both ways", (path, route) => {
    expect(parse(path)).toEqual(route)
    expect(pathOf(route)).toBe(path)
  })
  it.each([["/nonsense", "/"], ["/week/2027-02-30", "/week"], ["/settings/x", "/settings/general"], ["/settings/integrations/x", "/settings/integrations"], ["/0-days", "/"]])("%s falls back to %s", (path, good) => {
    expect(pathOf(parse(path))).toBe(good)
  })
})

describe("the app", () => {
  it("opens what the address names, and goes back", async () => {
    history.replaceState(null, "", "/month/2027-02-03")
    render(<App api={new FakeApi()} />)
    expect(await screen.findByRole("heading", { level: 1, name: /2027/ })).toBeTruthy()
    fireEvent.click(screen.getByRole("button", { name: t.next }))
    expect(location.pathname).toBe("/month/2027-03-03")
    fireEvent.click(screen.getByRole("button", { name: t.settings }))
    expect(location.pathname).toBe("/settings/general")
    fireEvent.click(screen.getByRole("button", { name: t.sections.integrations }))
    fireEvent.click(await screen.findByRole("button", { name: /iCloud/ }))
    expect(location.pathname).toBe("/settings/integrations/icloud")
    expect(document.title).toContain(t.settings)
    await back()
    await waitFor(() => expect(screen.getByRole("button", { name: /iCloud/ })).toBeTruthy())
    fireEvent.click(screen.getByRole("button", { name: t.title }))
    expect(location.pathname, "the calendar stays where it was").toBe("/month/2027-03-03")
  })
  it("opens a settings page directly, and the last view after it", async () => {
    localStorage.setItem("view", "month")
    history.replaceState(null, "", "/settings/keys")
    render(<App api={new FakeApi()} />)
    expect(await screen.findByRole("heading", { level: 2, name: t.sections.keys })).toBeTruthy()
    fireEvent.keyDown(document.body, { key: "Escape" })
    expect(location.pathname).toBe("/month")
  })
  it("goes on to signing up when the website sends someone new", () => {
    const leave = vi.fn()
    history.replaceState(null, "", "/?new")
    void website(leave).account!.signIn(true)
    history.replaceState(null, "", "/")
    void website(leave).account!.signIn(true)
    expect(leave.mock.calls).toEqual([["/auth/sign-in?new", true], ["/auth/sign-in", true]])
    sessionStorage.clear()
  })
  it("comes back to the same page after signing in", () => {
    history.replaceState(null, "", "/month/2027-02-03")
    const leave = vi.fn()
    void website(leave).account!.signIn()
    history.replaceState(null, "", "/?signIn=denied")
    expect(returned()).toBe(t.signInFailures.denied)
    expect(location.pathname + location.search).toBe("/month/2027-02-03")
    history.replaceState(null, "", "/")
    expect(returned()).toBeUndefined()
    expect(location.pathname, "only once").toBe("/")
  })
})

describe("the way from page to page", () => {
  const taken: (() => void)[] = []
  let reduced = false
  const pages = () => screen.queryByRole("navigation", { name: t.settings })
  beforeEach(async () => {
    taken.length = 0
    reduced = false
    const match = window.matchMedia
    vi.spyOn(window, "matchMedia").mockImplementation((query) => (query.includes("reduced-motion") ? ({ matches: reduced } as MediaQueryList) : match(query)))
    Object.assign(document, { startViewTransition: (change: () => void) => (taken.push(change), { ready: Promise.reject(new Error("skipped")) }) })
    history.replaceState(null, "", "/week")
    render(<App api={new FakeApi()} />)
    await screen.findByRole("button", { name: t.settings })
    return () => {
      vi.restoreAllMocks()
      Reflect.deleteProperty(document, "startViewTransition")
    }
  })
  it("shows the old page until the browser has its picture", async () => {
    fireEvent.click(screen.getByRole("button", { name: t.settings }))
    expect(location.pathname).toBe("/settings/general")
    expect(pages()).toBeNull()
    expect(taken).toHaveLength(1)
    act(() => taken[0]!())
    expect(pages()).not.toBeNull()
    await back()
    expect(taken).toHaveLength(2)
    act(() => taken[1]!())
    expect(pages()).toBeNull()
  })
  it("does not move for people who want less motion, nor between days", () => {
    act(() => navigate({ area: "calendar", view: "week", day: "2027-02-03" }))
    reduced = true
    fireEvent.click(screen.getByRole("button", { name: t.settings }))
    expect(taken).toHaveLength(0)
    expect(pages()).not.toBeNull()
  })
})
