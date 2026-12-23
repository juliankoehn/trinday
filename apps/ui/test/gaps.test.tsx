import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, test } from "vitest"
import { App } from "../src/App"
import { addDays, dayOf, now } from "../src/dates"
import { cellAt, isCopy } from "../src/grid/press"
import { A, B, event, FakeApi } from "./fake-api"

const today = dayOf(now())
const tz = "Europe/Berlin"
const at = (day: string, start: string, end: string) => ({ kind: "timed" as const, start: `${day}T${start}`, end: `${day}T${end}`, tz })
const user = userEvent.setup()
let api: FakeApi

beforeEach(() => {
  localStorage.clear()
  // They would turn up on some days only.
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
})
const start = async () => {
  render(<App api={api} retryMs={20} />)
  await screen.findByRole("button", { name: "Persönlich" })
}
const card = (title: string) => screen.findByRole("button", { name: new RegExp(`^${title}`) })
const choose = async (label: string, option: string) => {
  await user.click(screen.getByRole("combobox", { name: label }))
  await user.click(await screen.findByRole("option", { name: option }))
}
const pick = async (el: Element, item: string) => {
  fireEvent.contextMenu(el, { clientX: 5, clientY: 5 })
  await user.click(await screen.findByRole("menuitem", { name: new RegExp(`^${item}`) }))
}
const all = () => [...api.events.values()]

describe("marks", () => {
  test("the editor sets colour, free and private, and the grid says so", async () => {
    api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    await user.click(await card("Focus"))
    await user.click(await screen.findByRole("radio", { name: "Red" }))
    await choose("Show as", "Free")
    await choose("Visibility", "Private")
    await user.click(screen.getByRole("button", { name: "Save" }))
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ color: "red", free: true, private: true }))
    const el = await card("Focus")
    expect(el.dataset.color).toBe("red")
    expect(el.getAttribute("aria-label")).toMatch(/Free, Private/)
  })

  test("the right click menu changes, copies and deletes", async () => {
    api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), rule: null, version: 1 }))
    await start()
    await pick(await card("Focus"), "Show as free")
    await waitFor(() => expect(api.events.get(A)?.free).toBe(true))
    await pick(await card("Focus"), "Duplicate")
    await waitFor(() => expect(all().map((e) => e.title)).toEqual(["Focus", "Focus"]))
    await pick(screen.getAllByRole("button", { name: /^Focus/ })[0], "Delete")
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }))
    await waitFor(() => expect(all()).toHaveLength(1))
  })

  test("copying a date of a series and pasting makes a single event", async () => {
    api.events.set(A, event(A, { title: "Standup", when: at(today, "09:00", "10:00"), rule: "FREQ=DAILY;COUNT=1", version: 1 }))
    await start()
    act(() => screen.getByRole("button", { name: /^Standup/ }).focus())
    await user.keyboard("{Control>}c{/Control}{Control>}v{/Control}")
    await waitFor(() => expect(all().map((e) => e.rule)).toEqual(["FREQ=DAILY;COUNT=1", null]))
    expect(all()[1]).toMatchObject({ title: "Standup", when: { start: `${today}T09:00`, end: `${today}T10:00` } })
  })

  test("a place on screen names its day and minute", () => {
    document.body.innerHTML = '<div data-cells="7" data-hours=""></div>'
    document.body.firstElementChild!.getBoundingClientRect = () => new DOMRect(100, 0, 700, 1440)
    expect(cellAt(350, 600)).toEqual({ day: 2, minute: 600 })
    expect(cellAt(50, 600)).toBeUndefined()
    document.body.innerHTML = ""
  })

  test("only a drag that ends with Ctrl copies", () => {
    expect(isCopy(new MouseEvent("pointerup", { ctrlKey: true }))).toBe(true)
    expect(isCopy(new MouseEvent("pointerup"))).toBe(false)
    expect(isCopy(new KeyboardEvent("keydown", { ctrlKey: true }))).toBe(false)
  })
})

describe("views", () => {
  const columns = () => document.querySelector("[data-hours]")?.getAttribute("data-cells")

  test("keys show several days, two weeks and the agenda", async () => {
    api.events.set(A, event(A, { title: "Trip", location: "Oslo", when: { kind: "allDay", start: addDays(today, -1), end: addDays(today, 2) }, version: 1 }))
    await start()
    await user.keyboard("{Control>}4{/Control}")
    expect(columns()).toBe("4")
    expect(screen.getByRole("radio", { name: "4 days" }).getAttribute("aria-checked")).toBe("true")
    await user.keyboard("x")
    expect(document.querySelector("[data-weeks]")?.getAttribute("data-weeks")).toBe("2")
    await user.keyboard("a")
    const day = screen.getByRole("region", { name: "Events" }).querySelector("section")!
    expect(within(day).getByText("Oslo")).toBeTruthy()
    expect(within(day).getByText(/^until/)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /^Trip/ }))
    expect(await screen.findByRole("textbox", { name: "Title" })).toHaveProperty("value", "Trip")
  })

  test("Shift and an arrow move the week by one day", async () => {
    await start()
    const first = () => document.querySelector("[data-cells]")!.parentElement!.querySelector("button")!.getAttribute("aria-label")
    const before = first()
    await user.keyboard("{Shift>}{ArrowRight}{/Shift}")
    expect(columns()).toBe("7")
    expect(first()).not.toBe(before)
  })

  test("weekends can be hidden, and the hours grow and shrink", async () => {
    await start()
    const height = () => parseFloat(document.querySelector<HTMLElement>("[data-hours]")!.parentElement!.style.height)
    const before = height()
    await user.keyboard("+")
    expect(height()).toBeGreaterThan(before)
    await user.keyboard("--")
    expect(height()).toBeLessThan(before)
    await user.keyboard("{Control>}k{/Control}")
    await user.type(await screen.findByRole("combobox", { name: "Search and commands" }), "hide week{Enter}")
    await waitFor(() => expect(columns()).toBe("5"))
  })
})

describe("one line in the palette", () => {
  const type = async (text: string) => {
    await user.keyboard("{Control>}k{/Control}")
    await user.type(await screen.findByRole("combobox", { name: "Search and commands" }), text)
  }
  test("Enter creates the event and shows its day", async () => {
    await start()
    await type("Dentist tomorrow 3pm")
    const option = await screen.findByRole("option", { name: /^Dentist/ })
    expect(option.textContent).toMatch(/3:00.PM/)
    await user.keyboard("{Enter}")
    await waitFor(() => expect(all()).toMatchObject([{ title: "Dentist", when: { start: `${addDays(today, 1)}T15:00`, end: `${addDays(today, 1)}T16:00` } }]))
  })
  test("without a date commands and events come first", async () => {
    await start()
    await type("settings")
    const options = await screen.findAllByRole("option")
    expect(options.map((option) => option.textContent)).toEqual([expect.stringMatching(/^Settings/), expect.stringMatching(/^settings/), "Add as a task"])
  })
})

describe("time zones", () => {
  test("an event of another zone is edited on its own clock and shown on mine", async () => {
    api.events.set(A, event(A, { title: "Tokyo sync", when: { kind: "timed", start: `${today}T18:00`, end: `${today}T19:00`, tz: "Asia/Tokyo" }, version: 1 }))
    await start()
    const el = await card("Tokyo sync")
    expect(el.getAttribute("aria-label")).not.toMatch(/6:00.PM/)
    await user.click(el)
    expect((await screen.findByRole("button", { name: "Time zone" })).textContent).toMatch(/^Tokyo/)
    const title = screen.getByRole("textbox", { name: "Title" })
    await user.type(title, "!{Enter}")
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ title: "Tokyo sync!", when: { start: `${today}T18:00`, end: `${today}T19:00`, tz: "Asia/Tokyo" } }))
  })

  test("picking another zone keeps the clock time", async () => {
    api.events.set(A, event(A, { title: "Call", when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    await user.click(await card("Call"))
    await user.click(await screen.findByRole("button", { name: "Time zone" }))
    await user.click(screen.getByRole("button", { name: "Time zone" }))
    await user.type(await screen.findByRole("combobox", { name: "Search for a city or time zone" }), "new york")
    await user.click(await screen.findByRole("option", { name: /^New York/ }))
    await user.click(screen.getByRole("button", { name: "Save" }))
    await waitFor(() => expect(api.events.get(A)?.when).toEqual({ kind: "timed", start: `${today}T09:00`, end: `${today}T10:00`, tz: "America/New_York" }))
  })

  test("the settings put another zone beside the hours", async () => {
    localStorage.setItem("settings", JSON.stringify({ zones: ["Asia/Kolkata"] }))
    await start()
    const axis = document.querySelector("[data-zone]")!
    expect(axis.querySelectorAll("span")).toHaveLength(23)
    expect(axis.textContent).toMatch(/:30/)
  })
})

describe("calendars", () => {
  test("a number shows the calendars of its set, 0 shows all", async () => {
    api.calendars.set(B, { id: B, name: "Work", color: "red", visible: true, version: 1, sets: [2] })
    await start()
    const visible = () => [...api.calendars.values()].map((c) => c.visible)
    await user.keyboard("2")
    await waitFor(() => expect(visible()).toEqual([false, true]))
    await user.keyboard("0")
    await waitFor(() => expect(visible()).toEqual([true, true]))
    await user.keyboard("7")
    expect((await screen.findAllByText(/^Set 7 has no calendar/)).length).toBeGreaterThan(0)
    expect(visible()).toEqual([true, true])
  })

  test("a calendar brings its own reminder, also when it is chosen later", async () => {
    api.calendars.set(B, { id: B, name: "Work", color: "red", visible: true, version: 1, reminders: [60], allDayReminders: [-540] })
    await start()
    await user.keyboard("n")
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "Plan")
    await choose("Calendar", "Work")
    const labels = () => within(screen.getByRole("group", { name: "Reminder" })).getAllByRole("combobox").map((box) => box.textContent)
    expect(labels()).toEqual(["1 hour before"])
    await user.click(screen.getByRole("switch", { name: "All day" }))
    expect(labels()).toEqual([expect.stringMatching(/^On the day/)])
  })

  test("the form saves reminder and sets", async () => {
    await start()
    await user.click(screen.getByRole("button", { name: "Edit Persönlich" }))
    await choose("Reminder, With a time", "15 min before")
    await user.click(screen.getByRole("button", { name: "Set 3" }))
    await user.click(screen.getByRole("button", { name: "Save" }))
    await waitFor(() => expect([...api.calendars.values()][0]).toMatchObject({ reminders: [15], sets: [3] }))
  })
})

describe("tasks", () => {
  const task = (over: object = {}) => ({ done: false, planned: false, due: null, minutes: 30, ...over })
  const list = async () => {
    await user.keyboard("u")
    return within(await screen.findByRole("complementary", { name: "Tasks" }))
  }

  test("a line becomes a task with a day and a length, and is not on the calendar", async () => {
    await start()
    const panel = await list()
    await user.type(panel.getByRole("textbox", { name: "Add a task" }), "Report by tomorrow 2h{Enter}")
    await waitFor(() => expect(all()).toMatchObject([{ title: "Report", reminders: [], task: { done: false, planned: false, due: addDays(today, 1), minutes: 120 } }]))
    expect(within(panel.getByRole("region", { name: "Upcoming" })).getByText("Report")).toBeTruthy()
    expect(document.querySelector("[data-key]")).toBeNull()
  })

  test("dragging it into the hours plans it there", async () => {
    api.events.set(A, event(A, { title: "Report", task: task({ minutes: 90 }), when: { kind: "allDay", start: today, end: addDays(today, 1) }, version: 1 }))
    localStorage.setItem("view", "day")
    await start()
    const panel = await list()
    const hours = document.querySelector<HTMLElement>("[data-hours]")!
    hours.getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
    hours.closest("[data-scroll]")!.getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
    const row = panel.getByRole("button", { name: /^Report/ })
    const at = (x: number, y: number) => ({ button: 0, buttons: 1, isPrimary: true, pointerId: 1, pointerType: "mouse", clientX: x, clientY: y })
    fireEvent.pointerDown(row, at(900, 100))
    fireEvent.pointerMove(document, at(300, 610))
    fireEvent.pointerUp(document, at(300, 610))
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ reminders: [10], task: { planned: true, minutes: 90 }, when: { start: `${today}T10:00`, end: `${today}T11:30` } }))
    expect((await card("Report, .*")).getAttribute("aria-label")).toMatch(/Task/)
  })

  test("it is ticked off in the list and in the grid, and taken off the calendar", async () => {
    api.events.set(A, event(A, { title: "Report", task: task({ planned: true, minutes: 60 }), when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    const panel = await list()
    await user.click(panel.getByRole("checkbox", { name: "Report done" }))
    await waitFor(() => expect(api.events.get(A)?.task?.done).toBe(true))
    await user.click(document.querySelector("[data-tick]")!)
    await waitFor(() => expect(api.events.get(A)?.task?.done).toBe(false))
    expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull()
    await pick(document.querySelector("[data-key]")!, "Take off the calendar")
    await waitFor(() => expect(api.events.get(A)?.task?.planned).toBe(false))
    expect(document.querySelector("[data-key]")).toBeNull()
  })

  test("another length on the calendar is the new length of the task", async () => {
    api.events.set(A, event(A, { title: "Report", task: task({ planned: true, minutes: 60 }), when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    act(() => document.querySelector<HTMLElement>("[data-key]")!.focus())
    await user.keyboard("{Alt>}{Shift>}{ArrowDown}{/Shift}{/Alt}")
    await waitFor(() => expect(api.events.get(A)?.task?.minutes).toBe(75))
  })
})

describe("found in review", () => {
  const task = (over: object = {}) => ({ done: false, planned: false, due: null, minutes: 30, ...over })
  const list = async () => {
    await user.keyboard("u")
    return within(await screen.findByRole("complementary", { name: "Tasks" }))
  }
  const palette = async (text: string) => {
    await user.keyboard("{Control>}k{/Control}")
    await user.type(await screen.findByRole("combobox", { name: "Search and commands" }), text)
  }
  const whole = { kind: "allDay", start: today, end: addDays(today, 1) } as const
  const saturday = Array.from({ length: 7 }, (_, i) => addDays(today, i)).find((day) => new Date(`${day}T00:00Z`).getUTCDay() === 6)!

  test("saving a task keeps what changed elsewhere meanwhile", async () => {
    api.events.set(A, event(A, { title: "Report", task: task(), when: whole, version: 1 }))
    await start()
    const panel = await list()
    await user.click(panel.getByRole("button", { name: /^Report/ }))
    await user.type(await screen.findByRole("textbox", { name: "Notes" }), "ask Ana")
    api.events.set(A, { ...api.events.get(A)!, color: "red", task: task({ done: true }), version: 2 })
    act(() => void window.dispatchEvent(new Event("focus")))
    await waitFor(() => expect(panel.getByRole("button", { name: /^Done/ })).toBeTruthy())
    await user.click(screen.getByRole("button", { name: "Save" }))
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ notes: "ask Ana", color: "red", task: { done: true } }))
  })

  test("deleting a task asks, and cancel keeps what was typed", async () => {
    api.events.set(A, event(A, { title: "Report", task: task(), when: whole, version: 1 }))
    await start()
    const panel = await list()
    const remove = async (choice: string) => {
      await user.click(await screen.findByRole("button", { name: "Delete" }))
      const dialog = within(await screen.findByRole("alertdialog", { name: "Delete task?" }))
      await user.click(dialog.getByRole("button", { name: choice }))
      await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull())
    }
    await user.click(panel.getByRole("button", { name: /^Report/ }))
    await user.type(await screen.findByRole("textbox", { name: "Notes" }), "ask Ana")
    await remove("Cancel")
    await waitFor(() => expect(api.events.get(A)?.notes).toBe("ask Ana"))
    await user.click(panel.getByRole("button", { name: /^Report/ }))
    await remove("Delete")
    await waitFor(() => expect(api.events.size).toBe(0))
  })

  test("a click outside saves the task and opens nothing", async () => {
    api.events.set(A, event(A, { title: "Report", task: task(), when: whole, version: 1 }))
    await start()
    const panel = await list()
    await user.click(panel.getByRole("button", { name: /^Report/ }))
    await user.type(await screen.findByRole("textbox", { name: "Notes" }), "ask Ana")
    await user.click(document.querySelector<HTMLElement>("[data-hours]")!)
    await waitFor(() => expect(api.events.get(A)?.notes).toBe("ask Ana"))
    expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull()
    expect(api.events.size).toBe(1)
  })

  test("a word that names a command or an event does not add one", async () => {
    api.events.set(A, event(A, { title: "Weekly", when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    await palette("today")
    expect((await screen.findAllByRole("option"))[0].textContent).toMatch(/^Today/)
    await user.keyboard("{Escape}")
    await palette("weekly")
    expect((await screen.findAllByRole("option"))[0].textContent).toMatch(/^Weekly.*9:00/)
  })

  test("the palette finds a task that is not on the calendar and opens it", async () => {
    api.events.set(A, event(A, { title: "Tax return", task: task(), when: whole, version: 1 }))
    await start()
    await palette("tax")
    await user.click(await screen.findByRole("option", { name: "Tax return" }))
    expect((await screen.findByRole("textbox", { name: "Title" }) as HTMLInputElement).value).toBe("Tax return")
  })

  test("an event on a hidden weekend is shown on its day", async () => {
    localStorage.setItem("settings", JSON.stringify({ weekends: false }))
    localStorage.setItem("view", "week")
    api.events.set(A, event(A, { title: "Party", when: at(saturday, "20:00", "22:00"), version: 1 }))
    await start()
    await palette("party")
    await user.click(await screen.findByRole("option", { name: /^Party/ }))
    expect((await screen.findByRole("textbox", { name: "Title" }) as HTMLInputElement).value).toBe("Party")
    expect(await card("Party")).toBeTruthy()
  })

  test("a small change leaves the time in the repeated hour of another zone alone", async () => {
    const when = { kind: "timed", start: "2026-10-24T21:30", end: "2026-10-24T22:00", tz: "America/New_York" } as const
    api.events.set(A, event(A, { title: "Late call", when, version: 1 }))
    await start()
    await palette("late call")
    await user.click(await screen.findByRole("option", { name: /^Late call/ }))
    await user.type(await screen.findByRole("textbox", { name: "Title" }), "!{Enter}")
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ title: "Late call!", when }))
  })

  test("colours in the menu answer to the keyboard, and other keys do nothing behind it", async () => {
    api.events.set(A, event(A, { title: "Call", when: at(today, "09:00", "10:00"), version: 1 }))
    localStorage.setItem("view", "day")
    await start()
    fireEvent.contextMenu(await card("Call"))
    const red = await screen.findByRole("menuitemradio", { name: "Red" })
    await user.keyboard("7")
    expect(screen.queryByText(/^Set 7/)).toBeNull()
    await user.click(red)
    await waitFor(() => expect(api.events.get(A)?.color).toBe("red"))
  })
})
