import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test } from "vitest"
import { App } from "../src/App"
import { addDays, dayOf, now } from "../src/dates"
import { A, event, FakeApi } from "./fake-api"

const today = dayOf(now())
const at = (start: string, end: string) => ({ kind: "timed" as const, start: `${today}T${start}`, end: `${today}T${end}`, tz: Intl.DateTimeFormat().resolvedOptions().timeZone })
let api: FakeApi
const user = userEvent.setup()

beforeEach(() => {
  localStorage.clear()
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

test("without a server the app says so, keeps the input and sends it later", async () => {
  await start()
  api.fail = "unavailable"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Train{Enter}")
  expect((await screen.findAllByText(/No connection to the server/)).length).toBeGreaterThan(0)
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
  await waitFor(() => expect(api.calendars.size).toBe(1))
})

test("the month shows long events in every week they touch", async () => {
  api.events.set(A, event(A, { title: "Trip", when: { kind: "allDay", start: today, end: addDays(today, 8) }, version: 1 }))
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
