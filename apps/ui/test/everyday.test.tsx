import { fireEvent, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, test, vi } from "vitest"
import { App } from "../src/App"
import type { Reminder } from "../src/core"
import { addDays, addMonths, dayOf, now, timeAt } from "../src/dates"
import { adapt, describeMinutes, tidy } from "../src/reminders"
import { search } from "../src/search"
import { describeReminder, type Shell } from "../src/shell"
import { A, B, event, FakeApi } from "./fake-api"

const today = dayOf(now())
const tz = "Europe/Berlin"
const at = (day: string, start: string, end: string) => ({ kind: "timed" as const, start: `${day}T${start}`, end: `${day}T${end}`, tz })
const user = userEvent.setup()
let api: FakeApi
let planned: Reminder[][]
let show: (key: string) => void
let shell: Shell & { quit: ReturnType<typeof vi.fn<() => void>>; background: ReturnType<typeof vi.fn<(on: boolean) => void>> }

beforeEach(() => {
  localStorage.clear()
  // They would turn up on some days only.
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
  planned = []
  shell = {
    plan: (reminders) => void planned.push(reminders),
    background: vi.fn<(on: boolean) => void>(),
    quit: vi.fn<() => void>(),
    onShow: (listener) => {
      show = listener
      return () => {}
    },
  }
})
const start = async () => {
  render(<App api={api} retryMs={20} shell={shell} />)
  await screen.findByRole("button", { name: "Persönlich" })
}
const choose = async (label: string, option: string) => {
  await user.click(screen.getByRole("combobox", { name: label }))
  await user.click(await screen.findByRole("option", { name: option }))
}

describe("reminders", () => {
  test("a new event gets the default, which the settings change", async () => {
    await start()
    await user.keyboard("n")
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "One{Enter}")
    await waitFor(() => expect([...api.events.values()].map((e) => e.reminders)).toEqual([[10]]))
    await user.keyboard("{Control>},{/Control}")
    await user.click(await screen.findByRole("button", { name: "Calendars and events" }))
    await choose("Reminder for new events", "30 min before")
    await user.click(within(screen.getByRole("navigation", { name: "Areas" })).getByRole("button", { name: "Calendar" }))
    await user.keyboard("n")
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "Two{Enter}")
    await waitFor(() => expect([...api.events.values()].find((e) => e.title === "Two")?.reminders).toEqual([30]))
  })

  test("reminders can be added, removed and follow the switch to all day and back", async () => {
    await start()
    await user.keyboard("n")
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "Trip")
    await user.click(screen.getByRole("button", { name: "Add reminder" }))
    const labels = () => within(screen.getByRole("group", { name: "Reminder" })).getAllByRole("combobox").map((box) => box.textContent)
    expect(labels()).toEqual(["At the start", "10 min before"])
    await user.click(screen.getByRole("switch", { name: "All day" }))
    expect(labels()).toEqual([expect.stringMatching(/^On the day, 9:00/)])
    await user.click(screen.getByRole("switch", { name: "All day" }))
    expect(labels()).toEqual(["At the start", "10 min before"])
    await user.click(within(screen.getByRole("group", { name: "Reminder" })).getAllByRole("combobox")[0])
    await user.click(await screen.findByRole("option", { name: "None" }))
    expect(labels()).toEqual(["10 min before"])
  })

  test("the shell gets what is due soon, also from hidden calendars, but nothing when switched off", async () => {
    api.events.set(A, event(A, { title: "Dentist", when: at(addDays(today, 2), "09:00", "10:00"), reminders: [10], version: 1 }))
    api.events.set(B, event(B, { title: "Far", when: at(addDays(today, 60), "09:00", "10:00"), reminders: [10], version: 1 }))
    await start()
    await waitFor(() => expect(planned.at(-1)?.map((r) => r.title)).toEqual(["Dentist"]))
    await user.click(screen.getByRole("button", { name: "Persönlich" }))
    await waitFor(() => expect([...api.calendars.values()][0].visible).toBe(false))
    expect(planned.at(-1)).toHaveLength(1)
    await user.click(screen.getByRole("button", { name: "Settings" }))
    await user.click(await screen.findByRole("switch", { name: "Notifications" }))
    await waitFor(() => expect(planned.at(-1)).toEqual([]))
  })

  test("nothing is planned before the events are there, or reminders would count as handled", async () => {
    api.fail = "unavailable"
    render(<App api={api} retryMs={20} shell={shell} />)
    expect(planned.flat()).toEqual([])
    api.events.set(A, event(A, { when: at(addDays(today, 1), "09:00", "10:00"), reminders: [10], version: 1 }))
    api.fail = undefined
    await waitFor(() => expect(planned.at(-1)).toHaveLength(1))
    expect(planned.every((plan) => plan.length === 1)).toBe(true)
  })

  test("a click on a notification opens the event on its day", async () => {
    const day = addDays(today, 30)
    api.events.set(A, event(A, { title: "Dentist", when: at(day, "09:00", "10:00"), version: 1 }))
    await start()
    show(`${A}|`)
    expect(((await screen.findByRole("textbox", { name: "Title" })) as HTMLInputElement).value).toBe("Dentist")
  })

  test("words for minutes", () => {
    expect([0, 10, 60, 120, 1440, 10080].map((m) => describeMinutes(m, false))).toEqual(["At the start", "10 min before", "1 hour before", "2 hours before", "1 day before", "1 week before"])
    expect([-540, 900, 9540].map((m) => describeMinutes(m, true).split(",")[0])).toEqual(["On the day", "The day before", "1 week before"])
    expect(tidy([30, 5, 30])).toEqual([5, 30])
    expect([adapt([], true), adapt([5, 60], true), adapt([-540], false)]).toEqual([[], [-540], [10]])
  })

  test("the notification names the time, and the day only when it is another one", () => {
    const base = { title: "x", location: "Room 1", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, done: null, meeting: null, eventId: A, calendarId: A, original: null, allDay: false, startsAt: "", endsAt: "" }
    const text = (reminder: Partial<Reminder>) => describeReminder({ ...base, start: "2026-12-23T09:00", end: "2026-12-23T10:00", at: "2026-12-23T07:50:00Z", ...reminder })
    expect(text({})).toMatch(/^9:00.AM–10:00.AM · Room 1$/)
    expect(text({ at: "2026-12-22T08:00:00Z" })).toMatch(/^Wed, December 23, 9:00/)
    expect(text({ location: "https://meet.jit.si/A", meeting: { service: "jitsi", url: "https://meet.jit.si/A" } })).not.toContain("https")
  })
})

describe("video calls", () => {
  test("a link shows a button in the editor and, while it is on, in the header", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null)
    const url = "https://meet.google.com/abc-defg-hij"
    const from = timeAt(today, 0)
    api.events.set(A, event(A, { title: "Standup", notes: `Join ${url}`, when: { kind: "timed", start: from, end: timeAt(addDays(today, 1), 0), tz }, version: 1 }))
    await start()
    await user.keyboard("j")
    expect(opened).toHaveBeenLastCalledWith(url, "_blank", "noopener,noreferrer")
    await user.click(await screen.findByRole("button", { name: "Join: Standup" }))
    expect(opened).toHaveBeenCalledTimes(2)
    await user.click(await screen.findByRole("button", { name: /^Standup/ }))
    expect(await screen.findByRole("button", { name: "Join with Google Meet" })).toBeTruthy()
    opened.mockRestore()
  })
})

describe("search", () => {
  const all = [
    event(A, { title: "Café mit Zoë", when: at("2026-12-10", "09:00", "10:00") }),
    event(B, { title: "Standup", location: "Cafeteria", when: at("2026-12-01", "09:00", "10:00"), rule: "FREQ=DAILY" }),
  ]
  const find = (query: string) => search(all, query, "2026-12-23T12:00").map((o) => `${o.title} ${o.start}`)
  test("ignores accents and case, needs every word and prefers titles", () => {
    expect(find("CAFE")).toEqual(["Café mit Zoë 2026-12-10T09:00", "Standup 2026-12-24T09:00"])
    expect(find("zoe caf")).toEqual(["Café mit Zoë 2026-12-10T09:00"])
    expect(find("zoe standup")).toEqual([])
    expect(find("  ")).toEqual([])
  })
  test("finds one changed date of a series and events years away", () => {
    const series = { ...all[1], exceptions: [{ original: "2027-01-05T09:00", details: { title: "Retro", location: "", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, when: at("2027-01-05", "11:00", "12:00") } }] }
    expect(search([series], "retro", "2026-12-23T12:00").map((o) => o.start)).toEqual(["2027-01-05T11:00"])
    expect(search([event(A, { title: "Old", when: at("2015-05-05", "09:00", "10:00") })], "old", "2026-12-23T12:00")).toHaveLength(1)
  })
  test("the palette opens a found event and runs commands", async () => {
    api.events.set(A, event(A, { title: "Dentist", when: at(addDays(today, 45), "09:00", "10:00"), version: 1 }))
    await start()
    await user.keyboard("{Control>}k{/Control}")
    await user.type(await screen.findByRole("combobox", { name: "Search and commands" }), "dent")
    await screen.findByRole("option", { name: /^Dentist/ })
    await user.keyboard("{Enter}")
    expect(((await screen.findByRole("textbox", { name: "Title" })) as HTMLInputElement).value).toBe("Dentist")
    await user.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull())
    await user.keyboard("{Control>}k{/Control}")
    await user.type(await screen.findByRole("combobox", { name: "Search and commands" }), "month{Enter}")
    await waitFor(() => expect(screen.getByRole("radio", { name: "Month" }).getAttribute("aria-checked")).toBe("true"))
  })
})

describe("settings", () => {
  test("light is the default, dark is kept for the next start", async () => {
    await start()
    expect(document.documentElement.dataset.theme).toBe("light")
    await user.click(screen.getByRole("button", { name: "Settings" }))
    await user.click(await screen.findByRole("radio", { name: "Dark" }))
    expect(document.documentElement.dataset.theme).toBe("dark")
    expect(JSON.parse(localStorage.getItem("settings")!).theme).toBe("dark")
  })
  test("unreadable settings fall back to the defaults", async () => {
    localStorage.setItem("settings", "{")
    await start()
    expect(document.documentElement.dataset.theme).toBe("light")
  })
  test("running in the background can be switched off, and Ctrl Q quits", async () => {
    await start()
    expect(shell.background).toHaveBeenLastCalledWith(true)
    await user.click(screen.getByRole("button", { name: "Settings" }))
    await user.click(await screen.findByRole("switch", { name: "Keep running in the background" }))
    expect(shell.background).toHaveBeenLastCalledWith(false)
    await user.keyboard("{Control>}q{/Control}")
    expect(shell.quit).toHaveBeenCalledOnce()
  })
})

describe("the card of an event", () => {
  const rest = (name: RegExp | HTMLElement) => fireEvent.pointerOver(name instanceof RegExp ? screen.getByRole("button", { name }) : name, { pointerType: "mouse", buttons: 0 })
  const card = () => screen.queryByRole("heading", { level: 2, name: /^(One|Two)$/ })?.textContent
  const two = async () => {
    api.events.set(A, event(A, { title: "One", notes: "Bring cake", location: "Room 1", when: at(today, "09:00", "10:00"), reminders: [10], version: 1 }))
    api.events.set(B, event(B, { title: "Two", when: at(today, "10:00", "11:00"), version: 1 }))
    await start()
  }
  test("stays open and filled while the pointer moves on to the next event", async () => {
    await two()
    rest(/^One/)
    await waitFor(() => expect(card()).toBe("One"))
    for (const text of ["Room 1", "Bring cake", "10 min before"]) expect(screen.getByText(text)).toBeTruthy()
    rest(/^Two/)
    const seen = new Set<string | undefined>()
    await waitFor(() => {
      seen.add(card())
      expect(card()).toBe("Two")
    }, { interval: 5 })
    expect([...seen]).toEqual(["One", "Two"])
  })
  test("closes on empty space, but not on the way into the card", async () => {
    await two()
    rest(/^One/)
    await waitFor(() => expect(card()).toBe("One"))
    rest(screen.getByRole("main"))
    rest(document.querySelector<HTMLElement>("[data-scroll]")!)
    fireEvent.pointerEnter(document.querySelector("[data-slot=hover-card-content]")!)
    fireEvent.pointerOver(document.querySelector("[data-slot=hover-card-content]")!)
    await new Promise((resolve) => setTimeout(resolve, 350))
    expect(card()).toBe("One")
    rest(document.querySelector<HTMLElement>("[data-scroll]")!)
    await waitFor(() => expect(card()).toBeUndefined())
  })
  test("stays open when the pointer leaves the calendar for the card", async () => {
    await two()
    rest(/^One/)
    await waitFor(() => expect(card()).toBe("One"))
    // React makes the leaving and entering of both elements out of this one event.
    const content = document.querySelector("[data-slot=hover-card-content]")!
    fireEvent.pointerOut(screen.getByRole("button", { name: /^One/ }), { relatedTarget: content, pointerType: "mouse" })
    await new Promise((resolve) => setTimeout(resolve, 350))
    expect(card()).toBe("One")
    fireEvent.pointerOut(content, { relatedTarget: document.body, pointerType: "mouse" })
    await waitFor(() => expect(card()).toBeUndefined())
  })
  test("edits and deletes the event", async () => {
    await two()
    rest(/^One/)
    await user.click(await screen.findByRole("button", { name: "Edit event" }))
    expect(((await screen.findByRole("textbox", { name: "Title" })) as HTMLInputElement).value).toBe("One")
    await user.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull())
    await new Promise((resolve) => setTimeout(resolve, 20))
    rest(/^Two/)
    await user.click(await screen.findByRole("button", { name: "Delete" }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }))
    await waitFor(() => expect([...api.events.keys()]).toEqual([A]))
  })
})

describe("areas", () => {
  test("the rail leads to the settings and back, and N works from there", async () => {
    await start()
    const areas = within(screen.getByRole("navigation", { name: "Areas" }))
    await user.click(areas.getByRole("button", { name: "Settings" }))
    expect(screen.queryByRole("button", { name: "Persönlich" })).toBeNull()
    await user.click(areas.getByRole("button", { name: "Calendar" }))
    expect(screen.getByRole("button", { name: "Persönlich" })).toBeTruthy()
    await user.keyboard("?")
    expect(screen.getByRole("heading", { name: "Keyboard shortcuts" })).toBeTruthy()
    ;(document.activeElement as HTMLElement).blur()
    await user.keyboard("n")
    expect(await screen.findByRole("textbox", { name: "Title" })).toBeTruthy()
  })
})

describe("creating with the mouse", () => {
  const press = (el: Element, from: number, to = from) => {
    fireEvent.pointerDown(el, { button: 0, clientX: 10, clientY: from })
    fireEvent.pointerUp(el, { button: 0, clientX: 10, clientY: to })
    fireEvent.click(el, { clientX: 10, clientY: to })
  }
  const surface = () => document.querySelector("[data-slot=time-grid-surface]")!
  test("one click opens an hour, the click that closes it does not open another", async () => {
    await start()
    surface().getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
    press(surface(), 610)
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "Lunch")
    press(surface(), 900)
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull())
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull()
    await waitFor(() => expect([...api.events.values()].map(({ when }) => [when.start.slice(11), when.end.slice(11)])).toEqual([["10:00", "11:00"]]))
  })
  test("a date is typed or picked from a month", async () => {
    await start()
    await user.keyboard("n")
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "Trip")
    await user.click(screen.getByRole("button", { name: "Pick: Start date" }))
    const target = `${today.slice(0, 7)}-15`
    const long = new Date(`${target}T00:00Z`).toLocaleDateString("en", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" })
    await user.click(within(await screen.findByRole("dialog", { name: "Start date" })).getByRole("gridcell", { name: new RegExp(long) }))
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Start date" })).toBeNull())
    await user.click(screen.getByRole("button", { name: "Create" }))
    await waitFor(() => expect([...api.events.values()][0]?.when.start.slice(0, 10)).toBe(target))
  })
  test("the calendar follows a new event to another week", async () => {
    await start()
    await user.keyboard("n")
    await user.click(await screen.findByRole("button", { name: "Pick: Start date" }))
    const picker = within(await screen.findByRole("dialog", { name: "Start date" }))
    await user.click(picker.getByRole("button", { name: "Next month" }))
    const target = `${addMonths(today, 1).slice(0, 7)}-15`
    const long = new Date(`${target}T00:00Z`).toLocaleDateString("en", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" })
    await user.click(picker.getByRole("gridcell", { name: new RegExp(long) }))
    await waitFor(() => expect(screen.getByRole("button", { name: /^New event/ })).toBeTruthy(), { timeout: 2000 })
    expect(screen.getByRole("textbox", { name: "Title" })).toBeTruthy()
  })
})
