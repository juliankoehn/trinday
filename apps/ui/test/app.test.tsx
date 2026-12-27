import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { useState } from "react"
import { Popover, PopoverContent } from "@ui-sdk/react/popover"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import type { Edit } from "../src/core"
import { Editor } from "../src/parts/Editor"
import { addDays, dayOf, now } from "../src/dates"
import { A, event, FakeApi, HOME } from "./fake-api"

const today = dayOf(now())
const at = (start: string, end: string) => ({ kind: "timed" as const, start: `${today}T${start}`, end: `${today}T${end}`, tz: Intl.DateTimeFormat().resolvedOptions().timeZone })
let api: FakeApi
const user = userEvent.setup()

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

test("N creates an event that is saved, and undo removes it", async () => {
  await start()
  await user.keyboard("n")
  await waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toBe("Title"))
  await user.keyboard("Lunch{Enter}")
  await waitFor(() => expect([...api.events.values()].map((e) => e.title)).toEqual(["Lunch"]))
  await user.click(await screen.findByRole("button", { name: "Undo" }))
  await waitFor(() => expect(api.events.size).toBe(0))
})

test("a click opens the details and saves a change", async () => {
  api.events.set(A, event(A, { title: "Standup", when: at("09:00", "10:00"), version: 1 }))
  await start()
  await user.click(await card("Standup"))
  const title = await screen.findByRole("textbox", { name: "Title" })
  await user.clear(title)
  await user.type(title, "Daily")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await waitFor(() => expect(api.events.get(A)?.title).toBe("Daily"))
})

test("changing a series asks which dates, cancel changes nothing", async () => {
  api.events.set(A, event(A, { title: "Standup", when: at("09:00", "10:00"), rule: "FREQ=DAILY;COUNT=1", version: 1 }))
  await start()
  ;(await card("Standup")).focus()
  await user.keyboard("{Delete}")
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }))
  expect(api.requests).toHaveLength(0)
  ;(await card("Standup")).focus()
  await user.keyboard("{Delete}")
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "All events" }))
  await waitFor(() => expect(api.events.size).toBe(0))
})

test("deleting an event asks once, and cancel keeps it", async () => {
  api.events.set(A, event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 }))
  await start()
  ;(await card("Dentist")).focus()
  await user.keyboard("{Delete}")
  await screen.findByText("“Dentist” will be deleted.")
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }))
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull())
  expect(api.requests).toHaveLength(0)
  ;(await card("Dentist")).focus()
  await user.keyboard("{Delete}")
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }))
  await waitFor(() => expect(api.events.size).toBe(0))
  expect(screen.queryByRole("alertdialog")).toBeNull()
})

test("a place opens on the map, a link does not", async () => {
  const opened = vi.spyOn(window, "open").mockReturnValue(null)
  api.events.set(A, event(A, { title: "Dentist", location: "Praxis Süd\nHauptstr. 1, Köln", when: at("09:00", "10:00"), version: 1 }))
  await start()
  await user.click(await card("Dentist"))
  await user.click(await screen.findByRole("button", { name: "Show on map" }))
  expect(opened.mock.calls[0][0]).toBe("https://www.openstreetmap.org/search?query=Hauptstr.%201%2C%20K%C3%B6ln")
  const field = screen.getByRole("textbox", { name: "Location" })
  await user.clear(field)
  expect(screen.queryByRole("button", { name: "Show on map" })).toBeNull()
  await user.type(field, "https://example.com/room")
  expect(screen.queryByRole("button", { name: "Show on map" })).toBeNull()
  opened.mockRestore()
})

test("without a server the app says so, keeps the input and sends it later", async () => {
  await start()
  api.fail = "unavailable"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Train{Enter}")
  expect((await screen.findAllByText(/^Offline/)).length).toBeGreaterThan(0)
  expect(await card("Train")).toBeTruthy()
  api.fail = undefined
  await waitFor(() => expect(api.events.size).toBe(1))
})

test("typing in a field does not trigger shortcuts, keys switch the view", async () => {
  await start()
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "mtw")
  expect(screen.getByRole("radio", { name: "Week" }).getAttribute("aria-checked")).toBe("true")
  await user.keyboard("{Escape}")
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull())
  await user.keyboard("m")
  expect(screen.getByRole("radio", { name: "Month" }).getAttribute("aria-checked")).toBe("true")
})

test("a new calendar can be added, hidden and deleted with its events", async () => {
  await start()
  await user.click(screen.getByRole("button", { name: "Add calendar" }))
  await user.type(await screen.findByRole("textbox", { name: "Name" }), "Sport{Enter}")
  await waitFor(() => expect(api.calendars.size).toBe(2))
  const sport = [...api.calendars.values()].find((c) => c.name === "Sport")!
  await user.click(await screen.findByRole("button", { name: "Sport" }))
  await waitFor(() => expect(api.calendars.get(sport.id)?.visible).toBe(false))
  await user.click(screen.getByRole("button", { name: "Edit Sport" }))
  await user.click(await screen.findByRole("button", { name: "Delete" }))
  await screen.findByText("“Sport” will be deleted.")
  expect(api.calendars.size).toBe(2)
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }))
  await waitFor(() => expect(api.calendars.size).toBe(1))
})

test("the month shows long events in every week they touch", async () => {
  // At the end of a month only the first of the weeks is on the page.
  const first = `${today.slice(0, 8)}01`
  api.events.set(A, event(A, { title: "Trip", when: { kind: "allDay", start: first, end: addDays(first, 8) }, version: 1 }))
  localStorage.setItem("view", "month")
  await start()
  expect((await screen.findAllByRole("button", { name: /^Trip/ })).length).toBeGreaterThanOrEqual(2)
})

test("cancelling the question about the series keeps what was typed", async () => {
  api.events.set(A, event(A, { title: "Standup", when: at("09:00", "10:00"), rule: "FREQ=DAILY;COUNT=1", version: 1 }))
  await start()
  await user.click(await card("Standup"))
  await user.type(await screen.findByRole("textbox", { name: "Notes" }), "bring slides")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Cancel" }))
  expect((await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Notes" })).value).toBe("bring slides")
  expect(api.requests).toHaveLength(0)
})

test("an open editor does not overwrite what another window changed", async () => {
  const mine = event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 })
  api.events.set(A, mine)
  await start()
  await user.click(await card("Dentist"))
  const title = await screen.findByRole("textbox", { name: "Title" })
  api.events.set(A, { ...mine, notes: "from elsewhere", version: 2 })
  window.dispatchEvent(new Event("focus"))
  await user.clear(title)
  await user.type(title, "Dr. Meyer")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await screen.findByText(/changed elsewhere/)
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Notes" }).value).toBe("from elsewhere")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await waitFor(() => expect(api.events.get(A)).toMatchObject({ title: "Dr. Meyer", notes: "from elsewhere" }))
})

test("the undo offer disappears with the next action", async () => {
  api.events.set(A, event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 }))
  await start()
  ;(await card("Dentist")).focus()
  await user.keyboard("{Delete}")
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }))
  await screen.findByRole("button", { name: "Undo" })
  await user.click(screen.getByRole("button", { name: "Persönlich" }))
  await waitFor(() => expect(screen.queryByRole("button", { name: "Undo" })).toBeNull())
})

test("events name their day and follow each other in time", async () => {
  const B = A.replace(/a$/, "1")
  api.events.set(B, event(B, { title: "Late", when: at("15:00", "16:00"), version: 1 }))
  api.events.set(A, event(A, { title: "Early", when: at("09:00", "10:00"), version: 1 }))
  await start()
  const late = await card("Late")
  expect(late.getAttribute("aria-label")).toMatch(/day, .*3:00/)
  expect((await card("Early")).compareDocumentPosition(late) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
})

test("a custom repeat: every second week on two days, five times", async () => {
  await start()
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Training")
  await user.click(screen.getByRole("combobox", { name: "Repeat" }))
  await user.click(await screen.findByRole("option", { name: "Custom …" }))
  const dialog = within(await screen.findByRole("dialog", { name: "Custom repeat" }))
  await user.click(dialog.getByRole("button", { name: "Increase Interval" }))
  for (const name of ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]) {
    const day = dialog.getByRole("button", { name })
    if ((day.getAttribute("aria-pressed") === "true") !== ["Monday", "Tuesday"].includes(name)) await user.click(day)
  }
  // The last pressed day cannot be released, so a second pass drops today's.
  for (const day of dialog.getAllByRole("button", { pressed: true })) if (!/Monday|Tuesday/.test(day.getAttribute("aria-label")!)) await user.click(day)
  await user.click(dialog.getByRole("radio", { name: "After" }))
  const count = dialog.getByRole("textbox", { name: "Number of events" })
  await user.clear(count)
  await user.type(count, "5{Enter}")
  expect(api.requests).toHaveLength(0)
  await user.click(dialog.getByRole("button", { name: "Done" }))
  expect((await screen.findByRole("combobox", { name: "Repeat" })).textContent).toMatch(/Every 2 weeks on Mon, Tue, 5 times/)
  await user.click(screen.getByRole("button", { name: "Create" }))
  await waitFor(() => expect([...api.events.values()][0]).toMatchObject({ title: "Training", rule: "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU;COUNT=5" }))
})

test("a conflict shows both versions and the chosen one stays", async () => {
  const mine = event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 })
  api.events.set(A, mine)
  await start()
  api.events.set(A, { ...mine, title: "Dr. Meyer", color: "red", version: 2 })
  await user.click(await card("Dentist"))
  await user.type(await screen.findByRole("textbox", { name: "Title" }), " 2")
  await user.click(screen.getByRole("button", { name: "Save" }))
  await user.click(await screen.findByRole("button", { name: /^1 change needs you/ }))
  const dialog = within(await screen.findByRole("dialog", { name: "Changed here and elsewhere" }))
  expect(dialog.getByText("Dentist 2")).toBeTruthy()
  expect(dialog.getByText("Dr. Meyer")).toBeTruthy()
  expect(dialog.queryByText(/^Show as/)).toBeNull()
  await user.click(dialog.getByRole("button", { name: "Keep mine" }))
  await waitFor(() => expect(api.events.get(A)?.title).toBe("Dentist 2"))
  await waitFor(() => expect(screen.queryByText(/^1 change needs you/)).toBeNull())
})

test("moving a new event through several days keeps its weekdays", async () => {
  const onChange = vi.fn()
  const Harness = () => {
    const [edit, setEdit] = useState<Edit>({ title: "", location: "", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, calendarId: A, rule: "FREQ=WEEKLY;BYDAY=MO,WE", when: { kind: "allDay", start: "2026-12-23", end: "2026-12-24" } })
    onChange(edit.rule)
    return <Popover open><PopoverContent><Editor defaults={() => []} edit={edit} original={null} isNew calendars={[]} connections={[]} contacts={[]} announced={false} onChange={setEdit} onSave={() => {}} onCancel={() => {}} onDelete={() => {}} /></PopoverContent></Popover>
  }
  render(<Harness />)
  // Every finished part of the date is reported: December 5, then January 5.
  const part = (name: RegExp) => within(screen.getByRole("group", { name: "From" })).getByRole("spinbutton", { name })
  await user.click(part(/day/i))
  await user.keyboard("05")
  await user.click(part(/month/i))
  await user.keyboard("01")
  await user.click(part(/year/i))
  await user.keyboard("2027")
  await waitFor(() => expect(onChange).toHaveBeenLastCalledWith("FREQ=WEEKLY;BYDAY=MO,TU"))
})

test("all day and back keeps the time of an event that ends at midnight", async () => {
  const when = { kind: "timed", start: "2026-12-23T22:00", end: "2026-12-24T00:00", tz: "Europe/Berlin" } as const
  const onChange = vi.fn()
  const Harness = () => {
    const [edit, setEdit] = useState<Edit>({ title: "", location: "", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, calendarId: A, rule: null, when })
    onChange(edit.when)
    return <Popover open><PopoverContent><Editor defaults={() => []} edit={edit} original={null} isNew calendars={[]} connections={[]} contacts={[]} announced={false} onChange={setEdit} onSave={() => {}} onCancel={() => {}} onDelete={() => {}} /></PopoverContent></Popover>
  }
  render(<Harness />)
  await user.click(screen.getByRole("switch"))
  expect(onChange).toHaveBeenLastCalledWith({ kind: "allDay", start: "2026-12-23", end: "2026-12-24" })
  await user.click(screen.getByRole("switch"))
  expect(onChange).toHaveBeenLastCalledWith(when)
})

test("clicking another event does not throw away an edit that cannot be saved", async () => {
  const mine = event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 })
  api.events.set(A, mine)
  api.events.set(HOME, event(HOME, { title: "Lunch", when: at("12:00", "13:00"), version: 1 }))
  await start()
  await user.click(await card("Dentist"))
  const title = await screen.findByRole("textbox", { name: "Title" })
  await user.type(title, " at noon")
  api.events.set(A, { ...mine, notes: "from elsewhere", version: 2 })
  window.dispatchEvent(new Event("focus"))
  await new Promise((resolve) => setTimeout(resolve, 50))
  await user.click(await card("Lunch"))
  await screen.findByText(/changed elsewhere/)
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).value).toBe("Dentist at noon")
})

test("one click closes an editor and opens the next event", async () => {
  api.events.set(A, event(A, { title: "Dentist", when: at("09:00", "10:00"), version: 1 }))
  api.events.set(HOME, event(HOME, { title: "Lunch", when: at("12:00", "13:00"), version: 1 }))
  await start()
  await user.click(await card("Dentist"))
  await screen.findByRole("textbox", { name: "Title" })
  await user.click(await card("Lunch"))
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).value).toBe("Lunch"))
  await user.type(screen.getByRole("textbox", { name: "Title" }), " break")
  await user.click(await card("Dentist"))
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Title" }).value).toBe("Dentist"))
  await waitFor(() => expect(api.events.get(HOME)?.title).toBe("Lunch break"))
})

test("a conflict names details only one version has", async () => {
  const mine = event(A, { title: "Dentist", when: at("09:00", "10:00"), reminders: [10], version: 1 })
  api.events.set(A, mine)
  await start()
  api.events.set(A, { ...mine, reminders: [60], version: 2 })
  await user.click(await card("Dentist"))
  await user.click(await screen.findByRole("button", { name: "Add reminder" }))
  await user.click(screen.getByRole("button", { name: "Save" }))
  await user.click(await screen.findByRole("button", { name: /^1 change needs you/ }))
  const dialog = within(await screen.findByRole("dialog", { name: "Changed here and elsewhere" }))
  expect(dialog.getByText("Reminder: 1 hour before")).toBeTruthy()
  expect(dialog.getAllByText(/^Reminder: /)).toHaveLength(2)
  expect(dialog.queryByText(/^Colour: /)).toBeNull()
})
