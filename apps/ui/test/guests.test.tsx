import { fireEvent, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test } from "vitest"
import { App } from "../src/App"
import type { CalendarEvent, Guest } from "../src/core"
import { addDays, dayOf, now } from "../src/dates"
import { contactsOf, mergeGuests, readGuests } from "../src/guests"
import { A, B, CLOUD, event, FakeApi, HOME } from "./fake-api"

const WORK = "00000000-0000-4000-8000-0000000000f2"
const today = dayOf(now())
const when = { kind: "timed" as const, start: `${today}T09:00`, end: `${today}T10:00`, tz: Intl.DateTimeFormat().resolvedOptions().timeZone }
const guest = (email: string, over: Partial<Guest> = {}): Guest => ({ email, name: "", optional: false, answer: "open", ...over })
const user = userEvent.setup()
let api: FakeApi
beforeEach(() => {
  localStorage.clear()
  // They would turn up on some days only.
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
  api.connections = [{ id: CLOUD, provider: "icloud", account: "me@example.com", state: "ready", syncedAt: 1, refused: [], unreadable: 0 }]
  api.calendars.set(WORK, { id: WORK, name: "Arbeit", color: "green", visible: true, version: 1, connection: CLOUD })
})
const button = (name: string | RegExp) => screen.findByRole("button", { name })
const card = (title: string) => button(new RegExp(`^${title},`))
const put = (over: Partial<CalendarEvent>, id = A) => api.events.set(id, event(id, { title: "Runde", calendarId: WORK, when, version: 1, ...over }))
const invitation = (over: Partial<CalendarEvent> = {}, id = A) => put({ title: "Einladung", locked: "invitation", answer: "open", organizer: { email: "kim@example.com", name: "Kim" }, guests: [guest("lou@example.com", { answer: "accepted" })], ...over }, id)
async function open(title?: string) {
  render(<App api={api} retryMs={20} />)
  await button("Persönlich")
  if (title) await user.click(await card(title))
}
const field = () => screen.findByRole("combobox", { name: "Add email address" })
const answer = async (name: string) => user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name }))

test("addresses are read with names, and what is none stays", () => {
  expect(readGuests('"Kim S." <Kim@Example.com>, lou@example.com; foo, a@b@c')).toEqual({ found: [{ email: "kim@example.com", name: "Kim S." }, { email: "lou@example.com", name: "" }], rest: "foo, a@b@c" })
  expect(contactsOf([event(A, { guests: [guest("lou@example.com")] }), event(B, { guests: [guest("lou@example.com", { name: "Lou" })], organizer: { email: "kim@example.com", name: "Kim" } })])).toEqual([{ email: "kim@example.com", name: "Kim" }, { email: "lou@example.com", name: "Lou" }])
})

test("guests are added, one is optional, and inviting asks first", async () => {
  put({ guests: [] })
  await open("Runde")
  await user.type(await field(), "Lou <lou@example.com>{Enter}")
  await user.type(await field(), "me@example.com{Enter}")
  await user.type(await field(), "sam@example.com,")
  await user.click(await button("sam@example.com: Required"))
  await button("sam@example.com: Optional")
  expect(screen.queryByRole("button", { name: /^me@/ })).toBeNull()
  await user.click(await button("Save"))
  await screen.findByText("Notify 2 guests?")
  expect(api.requests).toHaveLength(0)
  await answer("Change and send")
  await waitFor(() => expect(api.events.get(A)?.guests).toEqual([guest("lou@example.com", { name: "Lou" }), guest("sam@example.com", { optional: true })]))
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull()
  await user.keyboard("{Control>}z{/Control}")
  expect(api.requests).toHaveLength(1)
})

test("a typed address counts without Enter, and what is none stops saving", async () => {
  put({})
  await open("Runde")
  await user.type(await field(), "lou")
  await user.click(await button("Save"))
  await screen.findByText(/is not an email address/)
  expect(screen.queryByRole("alertdialog")).toBeNull()
  await user.type(await field(), "@example.com")
  await user.click(screen.getByRole("heading", { level: 1 }))
  await screen.findByText("Notify 1 guest?")
})

test("known people are suggested", async () => {
  put({})
  invitation({ when: { ...when, start: `${today}T12:00`, end: `${today}T13:00` } }, B)
  await open("Runde")
  await user.type(await field(), "ki")
  await user.click(await screen.findByRole("option", { name: /Kim/ }))
  await button("Kim: Required")
})

test("a cancelled question brings the editor back, and changes only for the user do not ask", async () => {
  put({ guests: [guest("lou@example.com", { answer: "accepted" })] })
  await open("Runde")
  await user.type(await screen.findByRole("textbox", { name: "Location" }), "Büro")
  await user.click(await button("Save"))
  await answer("Cancel")
  expect(((await screen.findByRole("textbox", { name: "Location" })) as HTMLInputElement).value).toBe("Büro")
  await user.clear(screen.getByRole("textbox", { name: "Location" }))
  await user.click(await screen.findByRole("radio", { name: "Red" }))
  await user.click(await button("Save"))
  await waitFor(() => expect(api.events.get(A)?.color).toBe("red"))
  expect(screen.queryByRole("alertdialog")).toBeNull()
})

test("deleting an event with guests asks first", async () => {
  put({ guests: [guest("lou@example.com")] })
  await open()
  ;(await card("Runde")).focus()
  await user.keyboard("{Delete}")
  await answer("Delete and cancel")
  await waitFor(() => expect(api.events.size).toBe(0))
})

test("own calendars cannot invite, and say why", async () => {
  put({ calendarId: HOME })
  await open("Runde")
  await screen.findByText(/^Your connected account sends the invitations/)
  expect(screen.queryByRole("combobox", { name: "Add email address" })).toBeNull()
})

test("an invitation waits in the sidebar until it is answered", async () => {
  const tomorrow = addDays(today, 1)
  invitation({ when: { ...when, start: `${tomorrow}T09:00`, end: `${tomorrow}T10:00` } })
  await open()
  const list = await screen.findByRole("region", { name: "Invitations" })
  await user.click(within(list).getByRole("button", { name: /Einladung/ }))
  const details = await screen.findByRole("dialog", { name: "Details" })
  expect(within(details).getByText("Invited by Kim")).toBeTruthy()
  await user.click(within(details).getByRole("button", { name: "Accept" }))
  await waitFor(() => expect(api.events.get(A)?.answer).toBe("accepted"))
  expect(within(details).getByRole("button", { name: "Accept" }).getAttribute("aria-pressed")).toBe("true")
  expect(screen.queryByRole("region", { name: "Invitations" })).toBeNull()
})

test("one date of a series can be declined", async () => {
  invitation({ rule: "FREQ=WEEKLY", answer: "accepted" })
  await open("Einladung")
  await user.click(await button("Decline"))
  await answer("Only this event")
  await waitFor(() => expect(api.events.get(A)?.exceptions).toMatchObject([{ original: `${today}T09:00`, details: { answer: "declined" } }]))
  expect(api.events.get(A)?.answer).toBe("accepted")
  expect((await card("Einladung")).getAttribute("aria-label")).toContain("You declined")
})

test("deleting an invitation says that it declines", async () => {
  invitation({ when: { ...when, start: `${today}T09:00`, end: `${addDays(today, 0)}T10:00` } })
  await open("Einladung")
  await user.click(within(await screen.findByRole("dialog", { name: "Details" })).getByRole("button", { name: "Delete" }))
  await screen.findByText(/the organizer learns that you are not coming/)
  await answer("Delete")
  await waitFor(() => expect(api.events.size).toBe(0))
})

test("commas in quoted names do not split, and a host needs a dot", () => {
  expect(readGuests('"Meyer, Kim" <kim@example.com>, lou@exa')).toEqual({ found: [{ email: "kim@example.com", name: "Meyer, Kim" }], rest: "lou@exa" })
})

test("own changes to the list keep answers and people from elsewhere", () => {
  const [lou, sam, kim] = ["lou@example.com", "sam@example.com", "kim@example.com"].map((email) => guest(email))
  const yes = { ...lou, answer: "accepted" as const }
  expect(mergeGuests([lou], [lou, sam], [yes, kim])).toEqual([yes, kim, sam])
  expect(mergeGuests([lou, sam], [{ ...lou, optional: true }], [yes, sam])).toEqual([{ ...yes, optional: true }])
})

test("splitting a series asks, also when only the colour changes", async () => {
  const start = addDays(today, -7)
  put({ rule: "FREQ=WEEKLY", when: { ...when, start: `${start}T09:00`, end: `${start}T10:00` }, guests: [guest("lou@example.com")] })
  await open("Runde")
  await user.click(await screen.findByRole("radio", { name: "Red" }))
  await user.click(await button("Save"))
  await answer("This and all following")
  await screen.findByText("Notify 1 guest?")
  await answer("Cancel")
  expect(api.requests).toHaveLength(0)
})

test("a click beside the editor keeps text that is no address", async () => {
  put({})
  await open("Runde")
  await user.type(await field(), "lou")
  await user.click(screen.getByRole("heading", { level: 1 }))
  await screen.findByText(/is not an email address/)
  expect(((await field()) as HTMLInputElement).value).toBe("lou")
  expect(api.requests).toHaveLength(0)
})

test("leaving the window does not finish a typed address", async () => {
  put({})
  await open("Runde")
  const input = await field()
  await user.type(input, "lou@example.co")
  fireEvent.blur(input)
  expect((input as HTMLInputElement).value).toBe("lou@example.co")
})

test("not deleting after all brings the edits back", async () => {
  put({ guests: [guest("lou@example.com")] })
  await open("Runde")
  await user.type(await screen.findByRole("textbox", { name: "Location" }), "Büro")
  await user.click(await button("Delete"))
  await answer("Cancel")
  expect(((await screen.findByRole("textbox", { name: "Location" })) as HTMLInputElement).value).toBe("Büro")
})

test("the colour of a series also counts for a date answered on its own", async () => {
  const { exceptions: _, id: __, calendarId: ___, rule: ____, task: _____, locked: ______, organizer: _______, version: ________, ...details } = event(A, { title: "Einladung", when, answer: "declined" })
  invitation({ rule: "FREQ=WEEKLY", exceptions: [{ original: `${today}T09:00`, details }] })
  await open()
  await user.pointer({ keys: "[MouseRight]", target: await card("Einladung") })
  await user.click(await screen.findByRole("menuitemradio", { name: "Red" }))
  await waitFor(() => expect(api.events.get(A)).toMatchObject({ color: "red", exceptions: [{ details: { color: "red" } }] }))
})

test("only invitations that are not over wait, however far ahead", async () => {
  const past = addDays(today, -1)
  const far = addDays(today, 500)
  invitation({ title: "Vorbei", when: { ...when, start: `${past}T09:00`, end: `${past}T10:00` } })
  invitation({ title: "Fern", when: { ...when, start: `${far}T09:00`, end: `${far}T10:00` } }, B)
  await open()
  const list = await screen.findByRole("region", { name: "Invitations" })
  within(list).getByRole("button", { name: /Fern/ })
  expect(within(list).queryByRole("button", { name: /Vorbei/ })).toBeNull()
})

test("undo does not reach past something others know about", async () => {
  put({ guests: [guest("lou@example.com")] })
  api.events.set(B, event(B, { title: "Allein", when: { ...when, start: `${today}T12:00`, end: `${today}T13:00` }, version: 1 }))
  await open()
  ;(await card("Allein")).focus()
  await user.keyboard("{Delete}")
  await answer("Delete")
  await waitFor(() => expect(api.events.size).toBe(1))
  ;(await card("Runde")).focus()
  await user.keyboard("{Delete}")
  await answer("Delete and cancel")
  await waitFor(() => expect(api.events.size).toBe(0))
  await user.keyboard("{Control>}z{/Control}")
  await screen.findByText(/cannot be undone because/)
  expect(api.events.size).toBe(0)
  await user.keyboard("{Control>}z{/Control}")
  await waitFor(() => expect(api.events.size).toBe(1))
})

test("another time is proposed where the provider passes it on", async () => {
  const tomorrow = addDays(today, 1)
  const instant = (time: string) => new Date(time).toISOString().replace(".000", "")
  invitation({ when: { ...when, start: `${tomorrow}T09:00`, end: `${tomorrow}T10:00` } })
  api.connections[0].provider = "microsoft365"
  await open()
  const wide = `${tomorrow}T09:00`
  history.pushState(null, "", `/day/${tomorrow}`)
  dispatchEvent(new PopStateEvent("popstate"))
  fireEvent.pointerEnter(await card("Einladung"), { pointerType: "mouse" })
  await user.click(await button("Propose another time"))
  const dialog = within(await screen.findByRole("dialog", { name: "Propose another time" }))
  dialog.getByText(/^Kim gets your proposal by email/)
  const hour = within(dialog.getByRole("group", { name: "Start time" })).getAllByRole("spinbutton")[0]
  await user.click(hour)
  await user.keyboard("{ArrowUp}{ArrowUp}")
  await user.click(dialog.getByRole("button", { name: "Send proposal" }))
  await waitFor(() => expect(api.commands).toEqual([{ action: "propose", event: A, original: null, start: instant(wide.replace("09:00", "11:00")), end: instant(wide.replace("09:00", "12:00")) }]))
  await screen.findByText("Proposal sent")
  expect(screen.queryByRole("dialog", { name: "Propose another time" })).toBeNull()
})
