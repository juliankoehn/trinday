import { fireEvent, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it, test, vi } from "vitest"
import { App } from "../src/App"
import { addDays, dayOf, now } from "../src/dates"
import { keepScale, PHONE } from "../src/phone"
import { A, event, FakeApi } from "./fake-api"

const today = dayOf(now())
const at = (day: string, start: string, end: string) => ({ kind: "timed" as const, start: `${day}T${start}`, end: `${day}T${end}`, tz: "Europe/Berlin" })
const user = userEvent.setup()
let api: FakeApi

beforeEach(() => {
  localStorage.clear()
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  const real = window.matchMedia.bind(window)
  vi.spyOn(window, "matchMedia").mockImplementation((query) => (query === PHONE ? ({ matches: true, addEventListener() {}, removeEventListener() {} } as unknown as MediaQueryList) : real(query)))
  api = new FakeApi()
})
afterEach(() => vi.restoreAllMocks())

const start = async () => {
  render(<App api={api} retryMs={20} />)
  await screen.findByRole("button", { name: "Sidebar" })
}
const nav = () => within(screen.getByRole("navigation", { name: "Areas" }))
const swipe = (by: number) => {
  const grid = screen.getByRole("region", { name: "Events" })
  fireEvent.touchStart(grid, { touches: [{ clientX: 200, clientY: 300 }] })
  fireEvent.touchEnd(grid, { changedTouches: [{ clientX: 200 + by, clientY: 310 }] })
}

test("it starts with three days, and a swipe goes on and back", async () => {
  await start()
  expect(location.pathname).toBe("/3-days")
  swipe(-120)
  expect(location.pathname).toBe(`/3-days/${addDays(today, 3)}`)
  swipe(120)
  expect(location.pathname).toBe("/3-days")
  swipe(20)
  expect(location.pathname).toBe("/3-days")
})

test("a tap shows the details, and editing starts from there", async () => {
  api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), version: 1 }))
  await start()
  await user.click(await screen.findByRole("button", { name: /^Focus/ }))
  const sheet = await screen.findByRole("dialog", { name: "Details" })
  expect(within(sheet).getByRole("heading", { name: "Focus" })).toBeTruthy()
  await user.click(within(sheet).getByRole("button", { name: "Edit event" }))
  const title = await screen.findByRole("textbox", { name: "Title" })
  await user.clear(title)
  await user.type(title, "Deep focus")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await waitFor(() => expect(api.events.get(A)?.title).toBe("Deep focus"))
})

test("a finger scrolls and never drags an event away", async () => {
  api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), version: 1 }))
  await start()
  const el = await screen.findByRole("button", { name: /^Focus/ })
  fireEvent.pointerDown(el, { button: 0, pointerId: 1, pointerType: "touch", clientX: 100, clientY: 100 })
  fireEvent.pointerMove(el, { pointerId: 1, pointerType: "touch", clientX: 100, clientY: 180 })
  expect(el.dataset.dragging).toBeUndefined()
})

test("tasks take the whole screen, and the calendar brings itself back", async () => {
  localStorage.setItem("tasks", "open")
  await start()
  expect(screen.getByRole("region", { name: "Events" })).toBeTruthy()
  await user.click(nav().getByRole("button", { name: "Tasks" }))
  expect(screen.getByRole("complementary", { name: "Tasks" })).toBeTruthy()
  expect(screen.queryByRole("region", { name: "Events" })).toBeNull()
  await user.click(nav().getByRole("button", { name: "Calendar" }))
  expect(screen.getByRole("region", { name: "Events" })).toBeTruthy()
})

test("the calendars open over the calendar and leave with a chosen day", async () => {
  await start()
  expect(screen.queryByRole("button", { name: "Persönlich" })).toBeNull()
  await user.click(screen.getByRole("button", { name: "Sidebar" }))
  const drawer = await screen.findByRole("dialog", { name: "Sidebar" })
  await user.click(within(drawer).getAllByText("15")[0])
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Sidebar" })).toBeNull())
  expect(location.pathname).toMatch(/-15$/)
})

describe("the zoom of Safari", () => {
  const contentOn = (agent: string, touch: number) => {
    document.head.innerHTML = '<meta name="viewport" content="width=device-width, initial-scale=1">'
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(agent)
    Object.defineProperty(navigator, "maxTouchPoints", { value: touch, configurable: true })
    keepScale()
    return document.querySelector<HTMLMetaElement>("meta")!.content
  }
  it("is limited on an iPhone only, where people can still zoom themselves", () => {
    expect(contentOn("Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1", 5)).toContain("maximum-scale=1")
    expect(contentOn("Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0 Mobile Safari/537.36", 5)).not.toContain("maximum-scale")
    expect(contentOn("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15", 0)).not.toContain("maximum-scale")
  })
})
