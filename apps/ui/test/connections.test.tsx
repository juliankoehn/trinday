import { website } from "../src/shell"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { ApiError, type Connection } from "../src/api"
import { dayOf, now } from "../src/dates"
import { exportFiles } from "../src/export"
import { type Grants, returnedGrant, takeGrant } from "../src/shell"
import { A, B, CLOUD, event, FakeApi, FakeDisk, HOME, SPORT } from "./fake-api"

const FAMILY = "00000000-0000-4000-8000-0000000000f1"
const today = dayOf(now())
const when = { kind: "timed" as const, start: `${today}T09:00`, end: `${today}T10:00`, tz: "Europe/Berlin" }
const cloud = (over: Partial<Connection> = {}): Connection => ({ id: CLOUD, provider: "icloud", account: "a@example.com", state: "ready", syncedAt: 1, refused: [], unreadable: 0, ...over })
const user = userEvent.setup()
let api: FakeApi
beforeEach(() => {
  localStorage.clear()
  // They would turn up on some days only.
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
  takeGrant()
})
const show = (grants?: Grants) => render(<App api={api} disk={new FakeDisk()} retryMs={20} shell={grants && { grants }} />)
const button = (name: string | RegExp) => screen.findByRole("button", { name })
const card = (title: string) => button(new RegExp(`^${title},`))
function link(readOnly = false) {
  api.connections = [cloud()]
  api.calendars.set(FAMILY, { id: FAMILY, name: "Familie", color: "green", visible: true, version: 1, connection: CLOUD, shared: true, readOnly })
}
const accounts = async () => {
  await screen.findByRole("button", { name: "Persönlich" })
  await user.keyboard("{Control>},{/Control}")
  await user.click(await button("Integrations"))
}

test("an account is connected with an app password, which is not kept", async () => {
  show()
  await user.click(await button("Connect a calendar"))
  await user.click(await button(/^iCloud/))
  const password = screen.getByLabelText(/App-specific password/) as HTMLInputElement
  expect(password.type).toBe("password")
  await user.type(screen.getByLabelText("Apple Account (email)"), "a@example.com")
  await user.type(password, "wrong")
  api.refuseSignIn = true
  await user.click(await button("Connect"))
  await screen.findByText(/^Apple refused the sign-in/)
  api.refuseSignIn = false
  await user.clear(password)
  await user.type(password, " abcd-efgh ")
  await user.click(await button("Connect"))
  await screen.findByText("Loading events …")
  expect(api.passwords).toEqual(["wrong", "abcd-efgh"])
  expect(document.body.innerHTML).not.toContain("abcd-efgh")
})

test.each(["iCloud", "Google Calendar", "Microsoft 365", "Nextcloud"])("whoever connects %s finds the privacy policy", async (name) => {
  show()
  await accounts()
  await user.click(await button(new RegExp(`^${name}`)))
  expect(screen.getByRole("link", { name: "Privacy policy" }).getAttribute("href")).toBe("https://example.com/privacy/")
})

test("integrations have a page each, and video calls say what they need", async () => {
  show()
  await accounts()
  expect(await button(/^Google Meet(?! ?Ready)/)).toBeTruthy()
  await user.click(await button(/^Google Meet/))
  await user.click(await button("Connect Google Calendar"))
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Google Calendar" }))
  await user.click(within(screen.getByRole("main")).getByRole("button", { name: "Integrations" }))
  await user.click(await button(/^Zoom Ready/))
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Zoom" }))
  expect(screen.queryByRole("button", { name: /^Connect/ })).toBeNull()
  const main = within(screen.getByRole("main"))
  await user.click(main.getByRole("button", { name: "Integrations" }))
  expect(document.activeElement).toBe(await button(/^Zoom/))
  await user.click(await button(/^iCloud/))
  expect(screen.getByRole("link", { name: "account.apple.com" }).getAttribute("href")).toBe("https://account.apple.com")
  expect(await button("Connect")).toBeTruthy()
  await user.click(within(screen.getByRole("navigation", { name: "Settings" })).getByRole("button", { name: "Integrations" }))
  await screen.findByRole("heading", { name: "Video calls" })
})

test("a server of the user is connected by its address, next to other accounts", async () => {
  link()
  show()
  await accounts()
  await user.click(await button(/^Nextcloud/))
  expect(screen.queryByText("a@example.com")).toBeNull()
  await user.type(screen.getByLabelText("User name"), "Kim")
  await user.type(screen.getByLabelText(/App password/), "geheim")
  expect((await button("Connect") as HTMLButtonElement).disabled).toBe(true)
  await user.type(screen.getByLabelText("Server address"), "cloud.example.org")
  api.fail = "invalid"
  await user.click(await button("Connect"))
  await screen.findByText(/^This address does not work/)
  api.fail = undefined
  await user.click(await button("Connect"))
  await screen.findByRole("region", { name: "Nextcloud, Kim" })
  expect(api.connections.map(({ provider, server, account }) => [provider, server, account])).toEqual([["icloud", undefined, "a@example.com"], ["nextcloud", "cloud.example.org", "Kim"]])
  api.connections[1].state = "signIn"
  api.announce()
  await user.type(await screen.findByLabelText(/App password/), "neu")
  await user.click(await button("Sign in"))
  await waitFor(() => expect(api.connections[1].state).toBe("ready"))
  expect(api.connections).toHaveLength(2)
})

test("a refused password asks for a new one, for the same account", async () => {
  link()
  api.connections[0].state = "signIn"
  show()
  await user.click(await button("Sign-in needed"))
  await user.type(screen.getByLabelText(/App-specific password/), "new")
  await user.click(await button("Sign in"))
  await screen.findByText(/Last synchronised/)
  expect(api.connections).toHaveLength(1)
})

test("disconnecting asks first and removes the calendars", async () => {
  link()
  show()
  await accounts()
  await user.click(await button(/^iCloud Connected/))
  await user.click(await button("Disconnect"))
  const dialog = await screen.findByRole("alertdialog")
  expect(api.connections).toHaveLength(1)
  await user.click(within(dialog).getByRole("button", { name: "Disconnect" }))
  await waitFor(() => expect(api.connections).toHaveLength(0))
  await user.click(screen.getByRole("button", { name: "Calendar" }))
  await button("Connect a calendar")
  expect(screen.queryByRole("button", { name: /Familie/ })).toBeNull()
})

test("a change the provider refused can be tried again or dropped", async () => {
  link()
  api.events.set(A, event(A, { title: "Fest", calendarId: FAMILY, when, version: 1 }))
  api.connections[0].refused = [A]
  show()
  expect((await card("Fest")).getAttribute("aria-label")).toContain("needs your decision")
  await user.click(await button("1 change needs you"))
  await user.click(await button("Discard: Fest"))
  await user.click(await button("Try again"))
  expect(api.commands).toEqual([{ action: "discard", event: A }, { action: "sync" }])
})

test("deleting from a shared calendar says that others lose the event too", async () => {
  link()
  api.events.set(A, event(A, { title: "Fest", calendarId: FAMILY, when, version: 1 }))
  show()
  ;(await card("Fest")).focus()
  await user.keyboard("{Delete}")
  await screen.findByText(/“Fest” will be deleted.*disappears for the others too/)
  await user.click(await button("Delete"))
  await waitFor(() => expect(api.events.size).toBe(0))
})

test("a calendar of an account can be renamed but not deleted", async () => {
  link()
  show()
  const section = await screen.findByRole("region", { name: "iCloud, a@example.com" })
  expect(within(section).getByRole("button", { name: "Familie, shared" })).toBeTruthy()
  await user.click(within(section).getByRole("button", { name: "Edit Familie" }))
  expect(await screen.findByText("Name and colour only apply in this app.")).toBeTruthy()
  expect(screen.queryByRole("button", { name: "Delete" })).toBeNull()
})

test("events of a calendar to read only show details, and only their colour changes", async () => {
  link(true)
  api.events.set(A, event(A, { title: "Schulfest", calendarId: FAMILY, when, version: 1 }))
  show()
  await user.click(await card("Schulfest"))
  const details = await screen.findByRole("dialog", { name: "Details" })
  expect(within(details).getByText("You can only read this calendar.")).toBeTruthy()
  expect(within(details).queryByRole("button")).toBeNull()
  await user.keyboard("{Escape}")
  const shown = await card("Schulfest")
  shown.focus()
  await user.keyboard("{Delete}")
  await user.keyboard("{Alt>}{ArrowDown}{/Alt}")
  await screen.findAllByText("You can only read this calendar.")
  expect(api.requests).toHaveLength(0)
  await user.pointer({ keys: "[MouseRight]", target: shown })
  expect(await screen.findByRole("menuitem", { name: "Details" })).toBeTruthy()
  expect(screen.queryByRole("menuitem", { name: /Delete|private|free/ })).toBeNull()
  await user.click(screen.getByRole("menuitemradio", { name: "Red" }))
  await waitFor(() => expect(api.events.get(A)?.color).toBe("red"))
})

test("events with guests cannot change, their copy goes on", async () => {
  link()
  api.events.set(A, event(A, { title: "Runde", calendarId: FAMILY, when, locked: "guests", version: 1 }))
  show()
  const shown = await card("Runde")
  shown.focus()
  await user.keyboard("{Control>}d{/Control}")
  await waitFor(() => expect(api.events.size).toBe(2))
  const copy = [...api.events.values()].find((one) => one.id !== A)!
  expect(copy.locked ?? null).toBeNull()
  expect(copy.calendarId).toBe(FAMILY)
})

test("new events avoid calendars to read only, and tasks stay in own ones", async () => {
  api.calendars.clear()
  link(true)
  api.calendars.set(SPORT, { id: SPORT, name: "Privat", color: "red", visible: true, version: 1, connection: CLOUD })
  api.calendars.set(HOME, { id: HOME, name: "Persönlich", color: "blue", visible: true, version: 1 })
  show()
  await button("Persönlich")
  await user.keyboard("n")
  const choice = await screen.findByRole("combobox", { name: "Calendar" })
  expect(choice.textContent).toContain("Privat (iCloud)")
  await user.click(choice)
  expect((await screen.findAllByRole("option")).map((one) => one.textContent)).toEqual(["Privat (iCloud)", "Persönlich"])
  await user.keyboard("{Escape}{Escape}")
  await user.keyboard("u")
  await user.type(await screen.findByRole("textbox", { name: "Add a task" }), "Bericht{Enter}")
  await waitFor(() => expect([...api.events.values()].find((one) => one.task)?.calendarId).toBe(HOME))
})

test("the export names the accounts", () => {
  link()
  const { files } = exportFiles({ calendars: api.calendars, events: new Map([[B, event(B)]]), connections: api.connections }, undefined, new Date())
  expect(JSON.parse(files.at(-1)!.text).connections).toEqual([{ id: CLOUD, provider: "icloud", account: "a@example.com" }])
})

const syncPage = async () => {
  show()
  await accounts()
  await user.click(await button("Calendar sync"))
  await screen.findByRole("region", { name: "Synced calendars" })
}
const row = (name: string) => screen.findByRole("listitem", { name })

test("a calendar is synced into others with a dialog", async () => {
  link()
  api.connections = [cloud({ provider: "googleCalendar" })]
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "red", visible: true, version: 1 })
  api.mirrors = [{ target: FAMILY, sources: [SPORT], refused: 1 }]
  await syncPage()
  await row("Sport shows up in Familie")
  within(await screen.findByRole("region", { name: "Familie" })).getByText(/refused one copy/)
  await user.click(await button("Sync a calendar"))
  const dialog = within(await screen.findByRole("dialog", { name: "Sync a calendar" }))
  expect(dialog.getByRole("button", { name: "Start syncing" }).hasAttribute("disabled")).toBe(true)
  await user.click(dialog.getByRole("combobox", { name: "From this calendar" }))
  await user.click(await screen.findByRole("option", { name: /^Persönlich/ }))
  expect(dialog.queryByRole("checkbox", { name: "Persönlich" })).toBeNull()
  // Only where it is of use.
  expect(dialog.queryByRole("radio", { name: "Grey" })).toBeNull()
  await user.click(dialog.getByRole("checkbox", { name: "Familie" }))
  await user.click(dialog.getByRole("checkbox", { name: "Sport" }))
  await user.click(dialog.getByRole("radio", { name: "Grey" }))
  await user.click(dialog.getByRole("button", { name: "Start syncing" }))
  // What came from elsewhere stays.
  await waitFor(() => expect(api.mirrors).toEqual([{ target: FAMILY, sources: [SPORT, HOME], titled: [], colors: { [HOME]: "gray" }, refused: 0 }, { target: SPORT, sources: [HOME], titled: [], colors: { [HOME]: "gray" }, refused: 0 }]))
  await row("Persönlich shows up in Sport")
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
})

test("a failed sync keeps the dialog open", async () => {
  link()
  await syncPage()
  await screen.findByText("Nothing is synced yet")
  await user.click(await button("Sync a calendar"))
  const dialog = within(await screen.findByRole("dialog", { name: "Sync a calendar" }))
  await user.click(dialog.getByRole("combobox", { name: "From this calendar" }))
  await user.click(await screen.findByRole("option", { name: /^Persönlich/ }))
  // The only one there is needs no choice.
  expect(dialog.getByRole("checkbox", { name: "Familie" }).getAttribute("aria-checked")).toBe("true")
  api.fail = "unavailable"
  await user.click(dialog.getByRole("button", { name: "Start syncing" }))
  await waitFor(() => expect(dialog.getByRole("button", { name: "Start syncing" }).hasAttribute("disabled")).toBe(false))
  expect(api.mirrors).toEqual([])
})

test("titles come along where the user wants it, and syncing ends", async () => {
  link()
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "red", visible: true, version: 1 })
  api.mirrors = [{ target: FAMILY, sources: [SPORT, HOME], titled: [SPORT], colors: { [SPORT]: "red" }, refused: 0 }]
  await syncPage()
  within(await row("Persönlich shows up in Familie")).getByText("Only “Busy”")
  await user.click(await button("Edit: Persönlich shows up in Familie"))
  const dialog = within(await screen.findByRole("dialog", { name: "Edit calendar sync" }))
  dialog.getByText(/may also see the title/)
  await user.click(dialog.getByRole("radio", { name: "With title, private" }))
  await user.click(dialog.getByRole("button", { name: "Save" }))
  await waitFor(() => expect(api.mirrors).toEqual([{ target: FAMILY, sources: [SPORT, HOME], titled: [SPORT, HOME], colors: { [SPORT]: "red" }, refused: 0 }]))
  await waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toBe("Edit: Persönlich shows up in Familie"))
  await user.click(await button("Edit: Persönlich shows up in Familie"))
  await user.click(await button("Stop syncing"))
  // The choice of the other one stays.
  await waitFor(() => expect(api.mirrors).toEqual([{ target: FAMILY, sources: [SPORT], titled: [SPORT], colors: { [SPORT]: "red" }, refused: 0 }]))
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "Persönlich shows up in Familie" })).toBeNull())
  await waitFor(() => expect(document.activeElement?.textContent).toBe("Sync a calendar"))
})

test("a calendar that can only be read takes no new copies", async () => {
  link(true)
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "red", visible: true, version: 1 })
  api.mirrors = [{ target: FAMILY, sources: [SPORT], refused: 0 }]
  await syncPage()
  await user.click(await button("Sync a calendar"))
  const dialog = within(await screen.findByRole("dialog", { name: "Sync a calendar" }))
  await user.click(dialog.getByRole("combobox", { name: "From this calendar" }))
  await user.click(await screen.findByRole("option", { name: /^Persönlich/ }))
  dialog.getByRole("checkbox", { name: "Sport" })
  expect(dialog.queryByRole("checkbox", { name: "Familie" })).toBeNull()
  await user.click(dialog.getByRole("button", { name: "Cancel" }))
  // One from before can be taken away, and nothing else.
  await user.click(await button("Edit: Sport shows up in Familie"))
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull()
  await user.click(await button("Stop syncing"))
  await waitFor(() => expect(api.mirrors).toEqual([]))
})

test("the user chooses which calendars of an account show up", async () => {
  link()
  const calendars = [{ id: "c1", name: "Ich", shared: false, chosen: true }, { id: "c2", name: "Ben", shared: true, chosen: true }]
  api.connections = [cloud({ calendars })]
  show()
  await accounts()
  await user.click(await button(/^iCloud Connected/))
  const list = await screen.findByRole("group", { name: "Your calendars" })
  const ben = within(list).getByRole("switch", { name: "Ben" })
  await user.click(ben)
  await waitFor(() => expect(ben.getAttribute("aria-checked")).toBe("false"))
  expect(document.activeElement).toBe(ben)
  expect(api.commands).toEqual([{ action: "choose", calendar: "c2", chosen: false }])
  for (const [fail, text] of [["refused", /^Bookings or events from the calendar sync go to this calendar/], ["stale", /^The provider does not have all changes/]] as const) {
    api.fail = fail
    await user.click(within(list).getByRole("switch", { name: "Ich" }))
    await screen.findByText(text)
    api.fail = undefined
  }
  expect(within(list).getByRole("switch", { name: "Ich" }).getAttribute("aria-checked")).toBe("true")
  await user.click(ben)
  await waitFor(() => expect(ben.getAttribute("aria-checked")).toBe("true"))
})

test("disconnecting asks again when copies stay at the provider", async () => {
  link()
  api.copiesLeft = true
  show()
  await accounts()
  await user.click(await button(/^iCloud Connected/))
  await user.click(await button("Disconnect"))
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Disconnect" }))
  await user.click(await button("Disconnect anyway"))
  await waitFor(() => expect(api.connections).toHaveLength(0))
})

test("copies that could not be deleted are named after the end", async () => {
  link()
  api.mirrors = [{ target: FAMILY, sources: [], refused: 2 }]
  show()
  await accounts()
  await user.click(await button("Calendar sync"))
  const family = await screen.findByRole("region", { name: "Remaining copies in Familie" })
  within(family).getByText(/2 copies cannot be deleted/)
  expect(within(family).queryByRole("button", { name: /^Stop/ })).toBeNull()
})

const GOOGLE = { provider: "googleCalendar", account: "ada@example.com" }
const comeBack = (reason: string) => {
  history.replaceState(null, "", `/settings/integrations/googleCalendar?connect=${reason}`)
  returnedGrant()
}

test("a Google account is connected at Google, without a password here", async () => {
  const begin = vi.fn<Grants["begin"]>(async () => {})
  show({ outside: true, begin })
  await accounts()
  await user.click(await button(/^Google Calendar/))
  expect(document.querySelector("input[type=password]")).toBeNull()
  await user.click(await button("Connect with Google Calendar"))
  expect(begin).toHaveBeenCalledWith("googleCalendar", "ws")
  await screen.findByText(/^It goes on in the browser/)
})

test("coming back from Google finishes once and forgets the address", async () => {
  comeBack("finish")
  expect(location.search).toBe("")
  api.connections = [cloud({ ...GOOGLE, account: "other@example.com" })]
  const finish = vi.fn(async () => void api.connections.push(cloud({ ...GOOGLE, id: SPORT, state: "new" })))
  show({ begin: async () => {}, finish })
  await screen.findByRole("heading", { name: "ada@example.com" })
  expect(finish).toHaveBeenCalledTimes(1)
  expect(finish).toHaveBeenCalledWith("googleCalendar", "ws", expect.any(String))
  await button("Connect another account")
})

test.each([
  ["denied", /^Access was not allowed/],
  ["anything", /leave both boxes for the calendar ticked at Google Calendar/],
])("coming back with %s says why nothing is connected", async (reason, text) => {
  comeBack(reason)
  const finish = vi.fn()
  show({ begin: async () => {}, finish })
  await screen.findByText(text)
  expect(finish).not.toHaveBeenCalled()
})

test("a message for the IT is there where an administrator may have to approve", async () => {
  api.approvals = { microsoft365: "https://app.example.com/auth/calendar/microsoft/approve" }
  history.replaceState(null, "", "/settings/integrations/microsoft365?connect=denied")
  returnedGrant()
  show({ begin: async () => {} })
  await screen.findByText(/send the message below to your IT/)
  await user.click(await button("Copy message for IT"))
  await screen.findByText("Message copied")
  expect(await navigator.clipboard.readText()).toContain("https://app.example.com/auth/calendar/microsoft/approve")
})

test("without one nobody is sent to their IT", async () => {
  show({ begin: async () => {} })
  await accounts()
  await user.click(await button(/^Microsoft 365/))
  await button("Connect with Microsoft 365")
  expect(screen.queryByRole("button", { name: "Copy message for IT" })).toBeNull()
})

test("a server without access to Google says so, and ended access is renewed there", async () => {
  api.connections = [cloud({ ...GOOGLE, state: "signIn" })]
  const begin = vi.fn<Grants["begin"]>(async () => {
    throw new ApiError("notFound")
  })
  history.replaceState(null, "", "/settings/integrations/googleCalendar")
  show({ begin })
  await screen.findByText(/^Access has ended/)
  await user.click(await button("Sign in"))
  await screen.findByText(/is not set up on this server/)
})

test("the website goes to the provider that was picked", async () => {
  const asked: string[] = []
  vi.stubGlobal("fetch", async (url: string) => {
    asked.push(url)
    return Response.json({ url: "https://login.example.com" })
  })
  vi.stubGlobal("BroadcastChannel", class { postMessage() {} addEventListener() {} removeEventListener() {} })
  const leave = vi.fn()
  const { grants } = website(leave)
  await grants!.begin("microsoft365", "ws")
  await grants!.finish!("microsoft365", "ws", "Europe/Berlin")
  await grants!.begin("googleCalendar", "ws")
  expect(asked).toEqual(["/auth/calendar/microsoft", "/auth/calendar/microsoft/finish", "/auth/calendar/google"])
  expect(leave).toHaveBeenCalledWith("https://login.example.com")
  vi.unstubAllGlobals()
})

test("the plan is shown only where there are plans", async () => {
  api.plan = { plan: "personal", set: { buffers: false, travel: false, questions: false, teams: false, brand: false, syncedCalendars: 2, offers: 1 } }
  show()
  await accounts()
  await user.click(await button("Plan"))
  const panel = within(await screen.findByRole("region", { name: "Personal" }))
  expect(panel.getByText("Active booking types").nextSibling?.textContent).toBe("1")
  expect(panel.getByText("Travel times").nextSibling?.textContent).toBe("Not included")
})

test("without plans nobody hears of them", async () => {
  show()
  await accounts()
  await button("Calendar sync")
  expect(screen.queryByRole("button", { name: "Plan" })).toBeNull()
})
