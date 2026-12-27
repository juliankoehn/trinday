import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test } from "vitest"
import { App } from "../src/App"
import type { CalendarEvent } from "../src/core"
import { dayOf, now } from "../src/dates"
import { A, CLOUD, event, FakeApi, HOME } from "./fake-api"

const GOOGLE = "00000000-0000-4000-8000-0000000000f1"
const OUTLOOK = "00000000-0000-4000-8000-0000000000f2"
const today = dayOf(now())
const when = { kind: "timed" as const, start: `${today}T09:00`, end: `${today}T10:00`, tz: Intl.DateTimeFormat().resolvedOptions().timeZone }
const user = userEvent.setup()
let api: FakeApi
beforeEach(() => {
  localStorage.clear()
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
  const account = { account: "me@example.com", state: "ready" as const, syncedAt: 1, refused: [], unreadable: 0 }
  api.connections = [{ ...account, id: CLOUD, provider: "googleCalendar" }, { ...account, id: "c2", provider: "microsoft365" }]
  api.calendars.set(GOOGLE, { id: GOOGLE, name: "Kopexa", color: "green", visible: true, version: 1, connection: CLOUD })
  api.calendars.set(OUTLOOK, { id: OUTLOOK, name: "Outlook", color: "red", visible: true, version: 1, connection: "c2" })
})
const button = (name: string | RegExp) => screen.findByRole("button", { name })
const put = (over: Partial<CalendarEvent>) => api.events.set(A, event(A, { title: "Runde", location: "", calendarId: GOOGLE, when, version: 1, ...over }))
async function open(title?: string) {
  render(<App api={api} retryMs={20} />)
  await button("Persönlich")
  if (title) await user.click(await button(new RegExp(`^${title},`)))
}
const place = () => screen.findByRole("group", { name: "Location" })

test("a new event gets a call, and the calendar that can make it", async () => {
  await open()
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Abstimmung")
  await user.click(await button("Microsoft Teams as the location"))
  expect((await place()).textContent).toContain("Microsoft Teams")
  await user.click(await button("Create"))
  await waitFor(() => expect([...api.events.values()][0]).toMatchObject({ title: "Abstimmung", calendarId: OUTLOOK, call: "teams", location: "" }))
})

test("a calendar without calls gets none, whoever it belongs to", async () => {
  api.calendars.set(OUTLOOK, { ...api.calendars.get(OUTLOOK)!, calls: false })
  await open()
  await user.keyboard("n")
  await button("Google Meet as the location")
  expect(screen.queryByRole("button", { name: "Microsoft Teams as the location" })).toBeNull()
})

test("an event that exists stays in its calendar", async () => {
  put({})
  await open("Runde")
  await button("Google Meet as the location")
  expect(screen.queryByRole("button", { name: "Microsoft Teams as the location" })).toBeNull()
  await user.type(screen.getByRole("textbox", { name: "Location" }), "Büro")
  expect(screen.queryByRole("button", { name: "Google Meet as the location" }), "a place counts more").toBeNull()
})

test("a call that is still to come can be taken away, and goes with another calendar", async () => {
  put({ call: "meet" })
  await open("Runde")
  await user.click(within(await place()).getByRole("button", { name: "Remove video call" }))
  await user.click(await button("Google Meet as the location"))
  await user.click(screen.getByRole("combobox", { name: "Calendar" }))
  await user.click(await screen.findByRole("option", { name: /Outlook/ }))
  await button("Microsoft Teams as the location")
  await user.click(await button("Save"))
  await waitFor(() => expect(api.events.get(A)).toMatchObject({ calendarId: OUTLOOK, call: null }))
})

test("without an account that makes calls nothing is offered", async () => {
  api.connections = [{ ...api.connections[0], provider: "icloud" }]
  put({ calendarId: HOME })
  await open("Runde")
  await screen.findByRole("textbox", { name: "Location" })
  expect(screen.queryByRole("button", { name: /as the location$/ })).toBeNull()
})

test("notes that hold the way into a Teams meeting stay", async () => {
  const link = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d"
  put({ calendarId: OUTLOOK, location: link, notes: `Agenda\nJoin: ${link}` })
  await open("Runde")
  expect((await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Notes" })).readOnly).toBe(true)
  await screen.findByText(/only be changed in Outlook/)
})

const usually = (kind: string, text = "") => localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"], usualPlace: { kind, text } }))

test("new events start at the usual place", async () => {
  usually("meet")
  await open()
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Abstimmung")
  const at = await place()
  expect(at.textContent).toContain("Google Meet")
  expect(at.querySelector("[data-brand=googleMeet]")).toBeTruthy()
  await user.click(await button("Create"))
  await waitFor(() => expect([...api.events.values()][0]).toMatchObject({ title: "Abstimmung", calendarId: GOOGLE, call: "meet", location: "" }))
})

test("a call goes to the own calendar, not to that of a colleague", async () => {
  const own = api.calendars.get(GOOGLE)!
  const colleague = "00000000-0000-4000-8000-0000000000e0"
  api.calendars.clear()
  api.calendars.set(colleague, { ...own, id: colleague, name: "sam@example.com", shared: true })
  api.calendars.set(GOOGLE, own)
  usually("meet")
  render(<App api={api} retryMs={20} />)
  await button("Kopexa")
  await user.keyboard("n")
  expect((await screen.findByRole("combobox", { name: "Calendar" })).textContent).toContain("Kopexa")
  await user.click(within(await place()).getByRole("button", { name: "Remove video call" }))
  await user.click(await button("Google Meet as the location"))
  expect(screen.getByRole("combobox", { name: "Calendar" }).textContent).toContain("Kopexa")
})

test("the usual call can be taken away, and needs an account that makes it", async () => {
  usually("teams")
  api.connections = api.connections.filter(({ provider }) => provider !== "microsoft365")
  api.calendars.delete(OUTLOOK)
  await open()
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Allein")
  await user.click(await button("Create"))
  await waitFor(() => expect([...api.events.values()][0]).toMatchObject({ title: "Allein", calendarId: HOME }))
  expect([...api.events.values()][0].call ?? null).toBeNull()
})

test("the usual place can be any text, chosen in the settings", async () => {
  await open()
  await user.keyboard("{Control>},{/Control}")
  await user.click(await button("Calendars and events"))
  await user.click(await screen.findByRole("combobox", { name: "Location for new events" }))
  await screen.findByRole("option", { name: "Microsoft Teams" })
  await user.click(await screen.findByRole("option", { name: "Own location" }))
  await user.type(await screen.findByRole("textbox", { name: "Own location" }), "Büro")
  await user.click(await button("Calendar"))
  await user.keyboard("n")
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Location" })).value).toBe("Büro")
})

test("the settings say where new events go and which calendars show up", async () => {
  const calendars = [{ id: "k1", name: "Outlook", shared: false, chosen: true }, { id: "k2", name: "Birthdays", shared: false, chosen: false }]
  api.connections = [api.connections[0], { ...api.connections[1], calendars }]
  await open()
  await user.keyboard("{Control>},{/Control}")
  await user.click(await button("Calendars and events"))
  const home = await screen.findByRole("combobox", { name: "Calendar" })
  expect(home.textContent).toContain("Persönlich")
  await user.click(home)
  await user.click(await screen.findByRole("option", { name: "Outlook (Microsoft 365)" }))
  const account = screen.getByRole("region", { name: "Microsoft 365, me@example.com" })
  expect(within(account).getByRole("switch", { name: "Outlook" }).closest("label")!.textContent).toContain("New events")
  await user.click(within(account).getByRole("switch", { name: "Birthdays" }))
  await waitFor(() => expect(api.commands).toEqual([{ action: "choose", calendar: "k2", chosen: true }]))

  await user.click(within(screen.getByRole("navigation", { name: "Areas" })).getByRole("button", { name: "Calendar" }))
  await user.keyboard("n")
  expect((await screen.findByRole("combobox", { name: "Calendar" })).textContent).toContain("Outlook")
  await user.keyboard("{Escape}")

  await user.keyboard("{Control>},{/Control}")
  await user.click(await button("Calendars and events"))
  await user.click(within(await screen.findByRole("region", { name: "Microsoft 365, me@example.com" })).getByRole("button", { name: /^Manage/ }))
  await screen.findByRole("heading", { level: 2, name: "Microsoft 365" })
})

test("accounts in the sidebar carry their logo", async () => {
  await open()
  const section = await screen.findByRole("region", { name: /^Google Calendar/ })
  expect(section.querySelector("[data-brand=googleCalendar]")).toBeTruthy()
})
