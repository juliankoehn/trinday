import { describeMinutes } from "../src/reminders"
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { App } from "../src/App"
import type { Booking, Offer, Shown, Ticket, Visitor } from "../src/booking/api"
import { another, isSlug, slugOf, tidy } from "../src/booking/hours"
import { hasPostcode } from "../src/booking/draft"
import { inTz, longDay, shortDay, w } from "../src/booking/words"
import { type Free, type PublicApi, PublicError, type Range, type Where } from "../src/book/api"
import * as i18n from "../src/i18n"
import { dayName } from "../src/booking/Schedules"
import { Book } from "../src/book/Book"
import { icsOf } from "../src/book/ics"
import { time } from "../src/grid/label"
import { calendarLinks } from "../src/book/links"
import { rangeOf } from "../src/book/Slots"
import { formatTime, t } from "../src/i18n"
import { CLOUD, FakeApi, HOME } from "./fake-api"

beforeEach(() => localStorage.clear())

const visitor: Visitor = { name: "Gast", email: "gast@example.com", notes: "Hallo", tz: "Europe/Berlin" }
const offer: Offer = { id: "o1", slug: "talk", title: "Gespräch", description: "", places: [], minutes: 30, lengths: [], step: 30, before: 0, after: 0, notice: 0, ahead: 60, firstDay: null, lastDay: null, perDay: null, perWeek: null, perGuest: null, notes: "optional", questions: [], eventTitle: "", thanks: "", redirect: "", confirm: false, active: true, scheduleId: "s1", calendarId: HOME }
const inDays = (n: number, hour = 10) => {
  const at = new Date(Date.now() + n * 86_400_000)
  at.setUTCHours(hour, 0, 0, 0)
  return at.toISOString().replace(".000", "")
}
const booking = (id: string, over: Partial<Booking> = {}): Booking => ({ id, offerId: "o1", title: "Gespräch", visitor, status: "accepted", reason: "", start: inDays(3), end: inDays(3, 11), eventId: null, undelivered: false, answer: null, said: "", place: "", placeByGuest: false, answers: [], ...over })

function prepared() {
  const api = new FakeApi()
  void api.booking("ws", { action: "savePage", page: { handle: "ada", name: "Ada", ignored: [], notify: true, lang: "de" }, tz: "Europe/Berlin", hours: "Arbeitszeit" })
  api.setup.offers = [offer]
  api.bookingCommands = []
  return api
}
const open = (api: FakeApi, path: string) => {
  history.replaceState(null, "", path)
  render(<App api={api} />)
}

describe("hours", () => {
  it("puts hours in order and joins what touches", () => {
    expect(tidy([[600, 720], [540, 600], [800, 900]])).toEqual([[540, 720], [800, 900]])
    expect(tidy([[600, 600]])).toBeUndefined()
    expect(another([])).toEqual([540, 1020])
    expect(another([[540, 1380]])).toBeUndefined()
    expect(another([[540, 1350]])).toEqual([1410, 1440])
  })
  it("names every day from a date Safari can read, which 2026-01-010 is not", () => {
    const format = vi.spyOn(i18n, "format")
    expect(new Set([0, 1, 2, 3, 4, 5, 6].map((day) => dayName(day))).size).toBe(7)
    for (const [day] of format.mock.calls) expect(day).toMatch(/^\d{4}-\d\d-\d\d$/)
    format.mockRestore()
  })
  it("makes links from titles", () => {
    expect(slugOf("Kennenlernen & Größe: Übung!")).toBe("kennenlernen-groesse-uebung")
    expect(slugOf("Café ☕")).toBe("cafe")
    expect([isSlug("a-b"), isSlug("a--b"), isSlug("-a"), isSlug("")]).toEqual([true, false, false, false])
  })
})

describe("the area for bookings", () => {
  it("says when the calendar of an offer cannot make its call", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.connections = [{ ...api.connections[0], id: CLOUD, provider: "microsoft365" }]
    api.calendars.set(HOME, { ...api.calendars.get(HOME)!, connection: CLOUD, calls: false })
    api.setup.offers = [{ ...offer, active: false, places: [{ id: "p1", kind: "teams", text: "" }] }]
    open(api, "/bookings")
    await screen.findByText(w.callCalendar("Microsoft Teams"))
    await user.click(screen.getByRole("switch", { name: w.activeName("Gespräch") }))
    expect(api.bookingCommands).toEqual([])
  })
  it("starts with a page and an address", async () => {
    const user = userEvent.setup()
    const api = new FakeApi()
    open(api, "/bookings")
    await user.type(await screen.findByLabelText(w.pageName), "Ada Löwe")
    expect(screen.getByLabelText<HTMLInputElement>(w.handle).value).toBe("ada-loewe")
    await user.clear(screen.getByLabelText(w.handle))
    await user.type(screen.getByLabelText(w.handle), "taken")
    await user.click(screen.getByRole("button", { name: w.startButton }))
    expect(await screen.findByText(w.handleTaken)).toBeTruthy()
    await user.clear(screen.getByLabelText(w.handle))
    await user.type(screen.getByLabelText(w.handle), "ada")
    await user.click(screen.getByRole("button", { name: w.startButton }))
    expect(await screen.findByRole("heading", { name: w.firstOffer, level: 2 })).toBeTruthy()
    expect(location.pathname).toBe("/bookings/offers/new")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers).toHaveLength(1))
    await waitFor(() => expect(location.pathname).toBe(`/bookings/offers/${api.setup.offers[0].id}`))
    expect(api.setup.offers[0]).toMatchObject({ slug: slugOf(w.firstOffer), calendarId: HOME, scheduleId: "s1", minutes: 30, active: true })
  })

  it("edits, switches off and deletes a booking type", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    const title = await screen.findByLabelText(w.title)
    await user.clear(title)
    await user.type(title, "Beratung")
    await user.click(screen.getByRole("button", { name: w.minutes(45) }))
    await user.click(screen.getByRole("button", { name: w.sections.after }))
    expect(location.pathname, "nothing is lost between the pages").toBe("/bookings/offers/o1/after")
    await user.click(await screen.findByRole("switch", { name: w.confirm }))
    await user.click(screen.getByRole("button", { name: w.save }))
    // A link that is out there stays.
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ title: "Beratung", slug: "talk", minutes: 45, confirm: true }))
    await user.click(screen.getByRole("button", { name: w.back }))
    expect(location.pathname, "nothing is left to save").toBe("/bookings/offers")
    await user.click(await screen.findByRole("switch", { name: w.activeName("Beratung") }))
    await waitFor(() => expect(api.setup.offers[0].active).toBe(false))
    await user.click(screen.getByRole("button", { name: /^Beratung/ }))
    await user.click(screen.getByRole("button", { name: w.remove }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: t.delete }))
    await waitFor(() => expect(api.setup.offers).toHaveLength(0))
  })

  it("offers several lengths and places", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    await user.click(await screen.findByRole("switch", { name: w.severalLengths }))
    const lengths = within(screen.getByRole("group", { name: w.offeredLengths }))
    await user.click(lengths.getByRole("button", { name: w.minutes(90) }))
    await user.click(lengths.getByRole("button", { name: w.minutes(30) }))
    await user.click(screen.getByRole("button", { name: w.addPlace }))
    await user.click(screen.getByRole("button", { name: w.save }))
    expect(await screen.findByText(w.placeEmpty)).toBeTruthy()
    await user.type(screen.getByLabelText(w.placeInput(1)), "Raum 1")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ minutes: 60, lengths: [60, 90], places: [{ kind: "address", text: "Raum 1" }] }))
  })

  it("asks own questions and shows them in the preview", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/form")
    await user.click(await screen.findByRole("button", { name: w.addQuestion }))
    await user.type(screen.getByLabelText(w.question), "Betriebsstätte")
    const preview = screen.getByRole("complementary", { name: w.preview })
    expect(await within(preview).findByLabelText(w.optional("Betriebsstätte"))).toBeTruthy()
    await user.click(screen.getByRole("switch", { name: w.required }))
    await user.type(within(preview).getByLabelText(w.yourName), "Kim")
    await user.type(within(preview).getByLabelText(w.yourEmail), "kim@example.com")
    await user.click(within(preview).getByRole("button", { name: w.book }))
    expect(within(preview).getByRole("alert").textContent).toBe(w.answerMissing("Betriebsstätte"))
    await user.type(within(preview).getByLabelText("Betriebsstätte"), "Halle 3")
    await user.click(within(preview).getByRole("button", { name: w.book }))
    expect(within(preview).getByRole("alert").textContent).toBe(w.previewBook)
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0].questions).toMatchObject([{ label: "Betriebsstätte", kind: "short", required: true, options: [] }]))
  })

  it("never saves from the preview that lies over the form", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/form")
    await user.click(await screen.findByRole("button", { name: w.preview }))
    const preview = within(await screen.findByRole("dialog"))
    await user.type(await preview.findByLabelText(w.yourName), "Kim")
    await user.type(preview.getByLabelText(w.yourEmail), "kim@example.com{Enter}")
    expect((await preview.findByRole("alert")).textContent).toBe(w.previewBook)
    expect(api.bookingCommands).toEqual([])
  })

  it("asks before it overwrites what changed on another device", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    await user.type(await screen.findByLabelText(w.title), "!")
    api.setup.offers = [{ ...api.setup.offers[0], description: "Von woanders" }]
    await user.click(screen.getByRole("button", { name: w.save }))
    expect(await screen.findByText(w.changedNow)).toBeTruthy()
    expect(api.setup.offers[0].title).toBe("Gespräch")
    await user.click(screen.getByRole("button", { name: w.save }))
    await user.click(await screen.findByRole("button", { name: w.saveAnyway }))
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ title: "Gespräch!", description: "" }))
  })

  it("needs a link for a place online", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.offers = [{ ...api.setup.offers[0], places: [{ id: "p1", kind: "online", text: "Zoom 123 456" }] }]
    open(api, "/bookings/offers/o1")
    await user.type(await screen.findByLabelText(w.title), "!")
    await user.click(screen.getByRole("button", { name: w.save }))
    expect(await screen.findByText(w.linkMissing)).toBeTruthy()
    expect(api.bookingCommands).toEqual([])
  })

  it("takes the calendar that can make the call", async () => {
    const user = userEvent.setup()
    const api = prepared()
    const work = "00000000-0000-4000-8000-0000000000f1"
    api.connections = [{ id: CLOUD, provider: "googleCalendar", account: "me@example.com", state: "ready", syncedAt: 1, refused: [], unreadable: 0 }]
    api.calendars.set(work, { id: work, name: "Kopexa", color: "green", visible: true, version: 1, connection: CLOUD })
    open(api, "/bookings/offers/o1")
    await user.click(await screen.findByRole("button", { name: w.addPlace }))
    const choose = async (label: string, option: string) => {
      await user.click(screen.getByRole("combobox", { name: label }))
      await user.click(await screen.findByRole("option", { name: option }))
    }
    await user.click(screen.getByRole("combobox", { name: w.placeKind(1) }))
    await screen.findByRole("option", { name: w.placeKinds.meet })
    expect(screen.queryByRole("option", { name: w.placeKinds.teams }), "no account for it").toBeNull()
    await user.click(screen.getByRole("option", { name: w.placeKinds.meet }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ calendarId: work, places: [{ kind: "meet", text: "" }] }))
    await choose(w.calendar, "Persönlich")
    await user.click(screen.getByRole("button", { name: w.save }))
    expect(await screen.findByText(w.callCalendar(t.services.meet))).toBeTruthy()
    expect(api.setup.offers[0].calendarId).toBe(work)
  })

  it("shows the times of the schedule and leads to them", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/times")
    const { weekly, id } = api.setup.schedules[0]
    const [from, until] = weekly[0][0]
    expect((await screen.findAllByText(`${time(from)}–${time(until)}`)).length).toBeGreaterThan(0)
    await user.click(screen.getByRole("button", { name: w.editSchedule }))
    expect(location.pathname).toBe(`/bookings/hours/${id}`)
  })

  it("reminds guests when the user wants, in their own words", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.mail = true
    open(api, "/bookings/offers/o1/after")
    const time = (minutes: number) => screen.getByRole("button", { name: describeMinutes(minutes, false) })
    await screen.findByRole("region", { name: w.reminders })
    expect(screen.queryByLabelText(w.reminderText), "there is nothing to say it in").toBeNull()
    await user.click(time(120))
    await user.click(time(120))
    await user.click(screen.getByRole("button", { name: w.back }))
    expect(location.pathname, "nothing changed").toBe("/bookings/offers")
    await user.click(await screen.findByRole("button", { name: /^Gespräch/ }))
    await user.click(await screen.findByRole("button", { name: w.sections.after }))
    await user.click(time(1440))
    await user.type(screen.getByLabelText(w.reminderText), " Bring die Karte mit ")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ reminders: [1440], reminderText: "Bring die Karte mit" }))
  })

  it("does not promise mail that nobody sends", async () => {
    const api = prepared()
    api.setup.mail = false
    open(api, "/bookings/offers/o1/after")
    await screen.findByLabelText(w.thanks)
    expect(screen.queryByRole("region", { name: w.reminders })).toBeNull()
  })

  it("leads to the page with the problem", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/after")
    await user.type(await screen.findByLabelText(new RegExp(`^${w.redirect}`)), "http://example.com")
    await user.click(screen.getByRole("button", { name: w.sections.limits }))
    await user.click(screen.getByRole("button", { name: w.save }))
    expect(await screen.findByText(w.redirectWrong)).toBeTruthy()
    expect(location.pathname).toBe("/bookings/offers/o1/after")
    expect(api.bookingCommands).toEqual([])
  })

  it("asks the server for free times without half-written texts", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    await user.clear(await screen.findByLabelText(w.title))
    await user.click(screen.getByRole("button", { name: w.minutes(45) }))
    await waitFor(() => expect(api.previews.at(-1)?.[1]).toMatchObject({ minutes: 45, title: "x", questions: [], active: true }))
  })

  it("changes the hours of a week and of one day", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/hours/s1")
    const monday = await screen.findByRole("group", { name: new Date("2026-01-05T12:00Z").toLocaleDateString(navigator.language, { weekday: "long" }) })
    await user.click(within(monday).getByRole("switch"))
    await user.click(screen.getByRole("button", { name: w.addException }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.schedules[0].weekly[0]).toEqual([]))
    expect(api.setup.schedules[0].weekly[1]).toEqual([[540, 1020]])
    expect(Object.values(api.setup.schedules[0].days)).toEqual([[]])
  })

  it("answers requests and says who is told", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.bookings = [booking("b1", { status: "pending" }), booking("b2", { status: "pending", start: inDays(4), end: inDays(4, 11) }), booking("b3", { start: inDays(-3), end: inDays(-3, 11) })]
    open(api, "/")
    await user.click(await screen.findByRole("button", { name: `${w.area}, ${w.waitingCount(2)}` }))
    await user.click(await within(await screen.findByRole("navigation", { name: w.area })).findByRole("button", { name: new RegExp(`^${w.tabs.list}`) }))
    const requests = await screen.findByRole("region", { name: w.requests })
    await user.click(within(requests).getAllByRole("button", { name: w.accept })[0])
    await waitFor(() => expect(api.setup.bookings[0].status).toBe("accepted"))
    await user.click(await screen.findByRole("button", { name: w.decline }))
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog.textContent).toContain(visitor.email)
    await user.type(within(dialog).getByRole("textbox"), "Urlaub")
    await user.click(within(dialog).getByRole("button", { name: w.decline }))
    await waitFor(() => expect(api.setup.bookings[1]).toMatchObject({ status: "declined", reason: "Urlaub" }))
    const past = await screen.findByRole("region", { name: w.past })
    await user.click(within(past).getByRole("button", { name: /2$/ }))
    expect(within(past).getAllByRole("listitem")).toHaveLength(2)
  })

  it("asks before unsaved changes are lost", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    await user.type(await screen.findByLabelText(w.title), " neu")
    await user.click(screen.getByRole("button", { name: w.back }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: t.cancel }))
    expect(location.pathname).toBe("/bookings/offers/o1")
    await user.click(screen.getByRole("button", { name: w.back }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: w.discard }))
    await waitFor(() => expect(location.pathname).toBe("/bookings/offers"))
    expect(api.bookingCommands).toEqual([])
  })

  it("can only be set up online, and keeps what was typed until then", async () => {
    const api = prepared()
    const user = userEvent.setup()
    open(api, "/bookings/offers/o1")
    const title = await screen.findByDisplayValue("Gespräch")
    await user.type(title, " neu")
    api.fail = "unavailable"
    act(() => void dispatchEvent(new Event("focus")))
    await screen.findByText(w.offline)
    expect(screen.queryByRole("textbox", { name: w.title })).toBeNull()
    expect(screen.queryByRole("button", { name: w.save })).toBeNull()
    api.fail = undefined
    act(() => void dispatchEvent(new Event("online")))
    expect(await screen.findByRole<HTMLInputElement>("textbox", { name: w.title })).toHaveProperty("value", "Gespräch neu")
    expect(screen.queryByText(w.offline)).toBeNull()
  })
  it.each(["offers", "hours", "page"])("shows no form for %s while offline", async (tab) => {
    const api = prepared()
    open(api, `/bookings/${tab}`)
    await screen.findByRole("heading", { level: 2, name: w.tabs[tab as "offers"] })
    api.fail = "unavailable"
    act(() => void dispatchEvent(new Event("focus")))
    await screen.findByText(w.offline)
    expect(within(screen.getByRole("main")).queryAllByRole("button")).toEqual([])
    expect(within(screen.getByRole("main")).queryAllByRole("textbox")).toEqual([])
  })
  it("still shows the bookings while offline", async () => {
    const api = prepared()
    api.setup.bookings = [booking("b1", { status: "pending" })]
    open(api, "/bookings/list")
    await screen.findByRole("button", { name: /Gast/ })
    api.fail = "unavailable"
    act(() => void dispatchEvent(new Event("focus")))
    await screen.findByText(w.offline)
    screen.getByRole("button", { name: /Gast/ })
    expect(screen.getByRole("button", { name: w.accept }).matches(":disabled")).toBe(true)
  })
  it("shows what came back by mail", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.bookings = [booking("b1", { answer: "accepted", said: "Darf mein Kollege mit?" }), booking("b2", { undelivered: true, place: "Raum 1", answers: [{ question: "Betriebsstätte", answer: "Halle 3" }, { question: "Geburtstag", answer: "1985-04-03" }, { question: "Einverstanden", answer: "✓" }] })]
    open(api, "/bookings/list")
    const [first, second] = await screen.findAllByRole("button", { name: /Gast/ })
    // Closed they stay short, and only what needs attention shows.
    expect(screen.queryByText("Darf mein Kollege mit?")).toBeNull()
    expect([within(first).queryByRole("img", { name: w.undelivered }), within(second).getByRole("img", { name: w.undelivered })]).toHaveLength(2)
    await user.click(first)
    expect(await screen.findByText(w.answers.accepted)).toBeTruthy()
    expect(screen.getByText("Darf mein Kollege mit?")).toBeTruthy()
    await user.click(second)
    expect(await screen.findByText(w.undelivered)).toBeTruthy()
    await waitFor(() => expect(screen.queryByText("Darf mein Kollege mit?")).toBeNull())
    for (const text of ["Raum 1", "Halle 3", i18n.format("1985-04-03", { day: "numeric", month: "long", year: "numeric" }), w.yes]) screen.getByText(text)
  })
  it("shows who else comes along, and what they answered", async () => {
    const user = userEvent.setup()
    const api = prepared()
    const companions = [{ name: "Kim", email: "kim@example.com" }, { name: "Bo", email: "bo@example.com" }, { name: "Lu", email: "lu@example.com" }]
    api.setup.bookings = [booking("b1", { visitor: { ...visitor, companions }, companions: [{ email: "kim@example.com", undelivered: false, answer: "declined" }, { email: "bo@example.com", undelivered: true, answer: null }] })]
    open(api, "/bookings/list")
    const row = await screen.findByRole("button", { name: /Gast/ })
    expect(row.textContent).toContain(w.andMore(3))
    expect(row.textContent).toContain(shortDay(inTz(inDays(3), "UTC")))
    await user.click(row)
    const said = (await screen.findByText(/^Kim/)).closest("ul")!
    expect(within(said).getAllByRole("listitem").map((one) => one.textContent)).toEqual([`Kim kim@example.com · ${w.reached.declined}`, `Bo bo@example.com · ${w.reached.lost}`, "Lu lu@example.com"])
  })
  it("says why nobody can answer here when someone else leads", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.bookings = [booking("b1", { status: "pending", leadId: "b0" })]
    open(api, "/bookings/list")
    await user.click(await screen.findByRole("button", { name: /Gast/ }))
    expect(await screen.findByText(w.team.ledByOther)).toBeTruthy()
    expect(screen.queryByRole("button", { name: w.accept })).toBeNull()
  })
  it("keeps what is over out of the way", async () => {
    const user = userEvent.setup()
    const api = prepared()
    api.setup.bookings = [booking("b1", { start: inDays(-3), end: inDays(-3, 11), visitor: { ...visitor, name: "Früher" } }), booking("b2")]
    open(api, "/bookings/list")
    await screen.findByRole("button", { name: /Gast/ })
    expect(screen.queryByRole("button", { name: /Früher/ })).toBeNull()
    await user.click(screen.getByRole("button", { name: new RegExp(`^${w.past}`) }))
    expect(await screen.findByRole("button", { name: /Früher/ })).toBeTruthy()
  })

  it("plans the way there only from an address it can read", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/limits")
    await user.click(await screen.findByRole("switch", { name: w.travel }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(screen.getAllByRole("alert").map((one) => one.textContent)).toContain(w.homeNeeded))
    expect(api.setup.offers[0].travel).toBeUndefined()
    cleanup()
    open(api, "/bookings/hours/s1")
    await user.type(await screen.findByRole("textbox", { name: new RegExp(`^${w.home}`) }), " Ring 1, 20095 Hamburg ")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.schedules[0].home).toBe("Ring 1, 20095 Hamburg"))
    cleanup()
    open(api, "/bookings/offers/o1/limits")
    await user.click(await screen.findByRole("switch", { name: w.travel }))
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: w.home }).value).toBe("Ring 1, 20095 Hamburg")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0].travel).toEqual({ most: 90 }))
  })
  it("takes the starting point next to the travel times", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1/limits")
    await user.click(await screen.findByRole("switch", { name: w.travel }))
    await user.type(screen.getByRole("textbox", { name: w.home }), "Ring 1{Enter}")
    expect(screen.getAllByRole("alert").map((one) => one.textContent)).toContain(w.homeNeeded)
    await user.type(screen.getByRole("textbox", { name: w.home }), ", 20095 Hamburg")
    await user.click(screen.getByRole("button", { name: w.saveHome }))
    await waitFor(() => expect(api.setup.schedules[0].home).toBe("Ring 1, 20095 Hamburg"))
    expect(api.setup.offers[0].travel).toBeUndefined()
    await waitFor(() => expect(screen.queryByRole("button", { name: w.saveHome })).toBeNull())
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers[0].travel).toEqual({ most: 90 }))
  })
  it("knows an address with a postal code", () => {
    expect(["Kai 1, 24103 Kiel", "24103 Kiel", "Ring 1\nA-1010 Wien", "8001 Zürich, Schweiz"].map(hasPostcode)).toEqual([true, true, true, true])
    expect(["", "Kiel", "24103", "Raum 24103", "Kai 12345678 Kiel"].map(hasPostcode)).toEqual([false, false, false, false, false])
  })

  it("turns mail for the host off", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/page")
    await user.click(await screen.findByRole("switch", { name: w.notify }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.page?.notify).toBe(false))
  })

  it("keeps calendars from blocking time", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/page")
    await user.click(await screen.findByRole("checkbox", { name: "Persönlich" }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.page?.ignored).toEqual([HOME]))
  })
})

class FakePublic implements PublicApi {
  slotsLeft = [inDays(3, 9), inDays(3, 10), inDays(4, 9)]
  asked: Range[] = []
  ticket: Ticket = { id: "t1", host: "Ada", title: "Gespräch", location: "https://meet.example.com/x", start: this.slotsLeft[0], end: new Date(Date.parse(this.slotsLeft[0]) + 30 * 60_000).toISOString(), status: "accepted", reason: "", visitor, handle: "ada", slug: "talk", confirm: false, companions: 0, mail: true, thanks: "", redirect: "", placeByGuest: false }
  refuse?: PublicError
  booked: unknown[][] = []
  key = "secret"
  shown: Shown = { slug: "talk", title: "Gespräch", description: "Kurz", places: [{ id: "p1", kind: "online", text: "" }], minutes: 30, lengths: [], confirm: false, notes: "optional", questions: [] }
  minutes: (number | undefined)[] = []
  wheres: (Where | undefined)[] = []
  reach: Free["reach"]
  async page(handle: string) {
    if (handle !== "ada") throw new PublicError("notFound")
    return { name: "Ada", offers: [this.shown] }
  }
  async free(_: string, __: string, range: Range, minutes?: number, where?: Where) {
    this.minutes.push(minutes)
    this.wheres.push(where)
    return { name: "Ada", offer: this.shown, reach: where && this.reach, slots: await this.slots("", range) }
  }
  async slots(_: string, range: Range) {
    this.asked.push(range)
    return this.slotsLeft.filter((slot) => slot >= range.from && slot < range.to)
  }
  async book(...all: unknown[]) {
    if (this.refuse) throw this.refuse
    this.booked.push(all)
    this.key = all[5] as string
    return { key: this.key, ticket: this.ticket }
  }
  async show(key: string) {
    if (key !== this.key) throw new PublicError("notFound")
    return this.ticket
  }
  async move(_: string, start: string) {
    return (this.ticket = { ...this.ticket, start })
  }
  async cancel(_: string, reason: string) {
    return (this.ticket = { ...this.ticket, status: "cancelled", reason })
  }
  async bring(_: string, companions: { name: string; email: string }[]) {
    if (this.refuse) throw this.refuse
    return (this.ticket = { ...this.ticket, visitor: { ...this.ticket.visitor, companions } })
  }
}
const visit = (api: PublicApi, address: string) => {
  history.replaceState(null, "", address)
  render(<Book api={api} />)
}
const pickDay = async (user: ReturnType<typeof userEvent.setup>, slot: string) => {
  const day = Number(inTz(slot, visitor.tz).slice(8, 10))
  const cells = await screen.findAllByRole("gridcell")
  const cell = await waitFor(() => {
    const found = screen.getAllByRole("gridcell").find((cell) => !cell.querySelector("[data-unavailable]") && !cell.matches("[data-unavailable]") && cell.textContent === String(day))
    if (!found) throw new Error(`no free ${day} in ${cells.length}`)
    return found
  })
  await user.click(cell.querySelector("button") ?? cell)
}

describe("the page for visitors", () => {
  it("shows the link of a call as soon as it is there, by its name", async () => {
    const api = new FakePublic()
    const url = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0?context=%7b%7d"
    api.ticket = { ...api.ticket, location: "", call: "teams" }
    visit(api, "/b#secret")
    await screen.findByText(w.callSoon("Microsoft Teams"))
    api.ticket = { ...api.ticket, location: url, call: null }
    const link = await screen.findByRole("link", { name: t.joinWith("Microsoft Teams") }, { timeout: 4000 })
    expect(link.getAttribute("href")).toBe(url)
    expect(screen.queryByText(w.callSoon("Microsoft Teams"))).toBeNull()
  })

  it("leads from the page to a booked time", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    visit(api, "/b/ada")
    await user.click(await screen.findByRole("link", { name: /Gespräch/ }))
    expect(location.pathname).toBe("/b/ada/talk")
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[1], visitor.tz)) }))
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(screen.getByText(w.nameMissing)).toBeTruthy()
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast")
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(screen.getByText(w.emailWrong)).toBeTruthy()
    await user.type(screen.getByLabelText(w.yourEmail), "@example.com")
    api.refuse = new PublicError("taken")
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(await screen.findByText(w.taken)).toBeTruthy()
    api.refuse = undefined
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[1], visitor.tz)) }))
    expect(screen.getByLabelText<HTMLInputElement>(w.yourName).value).toBe("Gast")
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(await screen.findByRole("heading", { name: w.done })).toBeTruthy()
    expect(api.booked).toEqual([["ada", "talk", api.slotsLeft[1], { name: "Gast", email: "gast@example.com", notes: "", tz: "Europe/Berlin", lang: navigator.language }, { minutes: 30, place: "p1", answers: {} }, expect.stringMatching(/^[0-9a-f]{64}$/)]])
    expect(location.pathname + location.hash).toBe(`/b#${api.key}`)
    expect(screen.getByText(w.keepMail(visitor.email))).toBeTruthy()
  })

  it("asks for the place first when the way there counts", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, travel: true, places: [{ id: "p1", kind: "address", text: "Kai 1, 24103 Kiel" }, { id: "p2", kind: "guest", text: "" }] }
    visit(api, "/b/ada/talk")
    await user.click(await screen.findByRole("button", { name: w.showTimes }))
    expect(screen.getByText(w.placeMissing)).toBeTruthy()
    await user.click(screen.getByRole("radio", { name: w.placeShown.guest }))
    await user.type(screen.getByLabelText(w.yourAddress), "Weg 3")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    expect(screen.getByText(w.addressUnknown)).toBeTruthy()
    await user.clear(screen.getByLabelText(w.yourAddress))
    await user.type(screen.getByLabelText(w.yourAddress), "https://maps.example/x, 20095 Hamburg")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    expect(screen.getByText(w.addressLink)).toBeTruthy()
    await user.clear(screen.getByLabelText(w.yourAddress))
    await user.type(screen.getByLabelText(w.yourAddress), "Weg 3, 20095  Hamburg")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    await waitFor(() => expect(api.wheres.at(-1)).toEqual({ place: "p2", detail: "Weg 3, 20095 Hamburg" }))
    await user.click(await screen.findByRole("button", { name: w.otherPlace }))
    await user.click(screen.getByRole("radio", { name: "Kai 1, 24103 Kiel" }))
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    await waitFor(() => expect(api.wheres.at(-1)).toEqual({ place: "p1" }))
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[1], visitor.tz)) }))
    expect(screen.queryByRole("radio")).toBeNull()
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    await user.click(screen.getByRole("button", { name: w.book }))
    await waitFor(() => expect(api.booked[0]?.[4]).toEqual({ minutes: 30, place: "p1", answers: {} }))
  })
  it("asks again when the host has taken the place away", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, travel: true, places: [{ id: "p1", kind: "address", text: "Kai 1, 24103 Kiel" }, { id: "p2", kind: "guest", text: "" }] }
    const free = api.free.bind(api)
    vi.spyOn(api, "free").mockImplementation(async (...given) => {
      const where = given[4]
      if (where && !api.shown.places.some(({ id }) => id === where.place)) throw new PublicError("invalid")
      return free(...given)
    })
    visit(api, "/b/ada/talk")
    await user.click(await screen.findByRole("radio", { name: "Kai 1, 24103 Kiel" }))
    api.shown = { ...api.shown, places: [{ id: "p2", kind: "guest", text: "" }, { id: "p3", kind: "address", text: "Ring 1, 20095 Hamburg" }] }
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    expect(await screen.findByRole("radio", { name: "Ring 1, 20095 Hamburg" })).toBeTruthy()
    expect(screen.queryByRole("radio", { name: "Kai 1, 24103 Kiel" })).toBeNull()
  })
  it("ignores a late answer about another place", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, travel: true, places: [{ id: "p2", kind: "guest", text: "" }] }
    const free = api.free.bind(api)
    let late = () => {}
    vi.spyOn(api, "free").mockImplementation(async (...given) => {
      const answer = await free(...given)
      if (!given[4]?.detail?.includes("München")) return { ...answer, reach: "fine" }
      await new Promise<void>((done) => (late = done))
      return { ...answer, reach: "far", slots: [] }
    })
    visit(api, "/b/ada/talk")
    await user.type(await screen.findByLabelText(w.yourAddress), "Weg 3, 80331 München")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    await user.click(await screen.findByRole("button", { name: w.otherPlace }))
    await user.clear(screen.getByLabelText(w.yourAddress))
    await user.type(screen.getByLabelText(w.yourAddress), "Weg 3, 20095 Hamburg")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    await waitFor(() => expect(api.wheres.at(-1)?.detail).toContain("Hamburg"))
    late()
    await new Promise((done) => setTimeout(done, 50))
    expect(screen.queryByText(w.tooFar("Ada"))).toBeNull()
  })
  it("says when a place is too far away", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, travel: true, places: [{ id: "p2", kind: "guest", text: "" }] }
    api.reach = "far"
    api.slotsLeft = []
    visit(api, "/b/ada/talk")
    await user.type(await screen.findByLabelText(w.yourAddress), "Weg 3, 80331 München")
    await user.click(screen.getByRole("button", { name: w.showTimes }))
    expect(await screen.findByText(w.tooFar("Ada"))).toBeTruthy()
  })

  it("lets visitors choose the length and the place, and asks the questions", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    const one = { hint: "", options: [], required: false }
    api.shown = {
      ...api.shown, lengths: [30, 60], notes: "no", places: [{ id: "p1", kind: "address", text: "Raum 1" }, { id: "p2", kind: "phone", text: "" }],
      questions: [{ ...one, id: "q1", label: "Themen", kind: "many", options: ["A", "B", "C"], required: true }, { ...one, id: "q2", label: "Alter", kind: "number" }, { ...one, id: "q3", label: "Einverstanden", kind: "check", required: true }],
    }
    visit(api, "/b/ada/talk")
    await user.click(await screen.findByRole("button", { name: w.minutes(60) }))
    await waitFor(() => expect(api.minutes.at(-1)).toBe(60))
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    const submit = () => user.click(screen.getByRole("button", { name: w.book }))
    const says = () => within(screen.getByRole("main")).getByRole("alert").textContent
    await submit()
    expect(says()).toBe(w.placeMissing)
    await user.click(screen.getByRole("radio", { name: w.placeShown.phone }))
    await submit()
    expect(says()).toBe(w.phoneWrong)
    await user.type(screen.getByLabelText(w.yourPhone), "040 123456")
    await submit()
    expect(says()).toBe(w.answerMissing("Themen"))
    await user.click(screen.getByRole("checkbox", { name: "C" }))
    await user.click(screen.getByRole("checkbox", { name: "A" }))
    await user.type(screen.getByLabelText(w.optional("Alter")), "alt")
    await submit()
    expect(says()).toBe(w.answerWrong("Alter"))
    await user.clear(screen.getByLabelText(w.optional("Alter")))
    await user.click(screen.getByRole("checkbox", { name: "Einverstanden" }))
    expect(screen.queryByLabelText(w.message)).toBeNull()
    await submit()
    await waitFor(() => expect(api.booked).toHaveLength(1))
    expect(api.booked[0][4]).toEqual({ minutes: 60, place: "p2", detail: "040 123456", answers: { q1: ["A", "C"], q3: ["✓"] } })
  })

  it("lets the guest change whom they bring", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.ticket = { ...api.ticket, companions: 2, visitor: { ...visitor, companions: [{ name: "Kim", email: "kim@example.com" }] } }
    visit(api, "/b#secret")
    await user.click(await screen.findByRole("button", { name: w.bring }))
    expect((screen.getByLabelText(w.nameOf(1)) as HTMLInputElement).value).toBe("Kim")
    await user.click(screen.getByRole("button", { name: w.addCompanion }))
    await user.type(screen.getByLabelText(w.nameOf(2)), "Bo")
    await user.type(screen.getByLabelText(w.emailOf(2)), visitor.email)
    await user.click(screen.getByRole("button", { name: w.bringSave }))
    expect(within(screen.getByRole("main")).getByRole("alert").textContent).toBe(w.companionTwice)
    expect(document.activeElement).toBe(screen.getByLabelText(w.emailOf(2)))
    await user.clear(screen.getByLabelText(w.emailOf(2)))
    await user.type(screen.getByLabelText(w.emailOf(2)), "bo@example.com")
    await user.click(screen.getByRole("button", { name: w.removeCompanion(1) }))
    await user.click(screen.getByRole("button", { name: w.bringSave }))
    expect(await screen.findByText("Bo")).toBeTruthy()
    expect(api.ticket.visitor.companions).toEqual([{ name: "Bo", email: "bo@example.com" }])
    // Nobody more is allowed by now, but someone can stay at home.
    cleanup()
    api.ticket = { ...api.ticket, companions: 0 }
    visit(api, "/b#secret")
    await user.click(await screen.findByRole("button", { name: w.bring }))
    expect(screen.queryByRole("button", { name: w.addCompanion })).toBeNull()
    cleanup()
    api.ticket = { ...api.ticket, visitor }
    visit(api, "/b#secret")
    await screen.findByRole("button", { name: w.cancelBooking })
    expect(screen.queryByRole("button", { name: w.bring })).toBeNull()
  })

  it("takes others along, each with an address of their own", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, companions: 2 }
    api.ticket = { ...api.ticket, visitor: { ...visitor, companions: [{ name: "Kim", email: "kim@example.com" }] } }
    visit(api, "/b/ada/talk")
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    const add = () => user.click(screen.getByRole("button", { name: w.addCompanion }))
    const submit = () => user.click(screen.getByRole("button", { name: w.book }))
    const says = () => within(screen.getByRole("main")).getByRole("alert").textContent
    await add()
    await add()
    expect(screen.queryByRole("button", { name: w.addCompanion }), "no more than two").toBeNull()
    await user.type(screen.getByLabelText(w.emailOf(1)), "Gast@example.com")
    await submit()
    expect(says()).toBe(w.companionName)
    await user.type(screen.getByLabelText(w.nameOf(1)), "Kim")
    await submit()
    expect(says(), "the guest is there anyway").toBe(w.companionTwice)
    await user.clear(screen.getByLabelText(w.emailOf(1)))
    await user.type(screen.getByLabelText(w.emailOf(1)), "kim@example.com")
    await user.click(screen.getByRole("button", { name: w.removeCompanion(2) }))
    expect(document.activeElement).toBe(screen.getByRole("button", { name: w.addCompanion }))
    // An empty row counts as nobody.
    await add()
    await submit()
    await waitFor(() => expect(api.booked).toHaveLength(1))
    expect(api.booked[0][4]).toMatchObject({ companions: [{ name: "Kim", email: "kim@example.com" }] })
    expect((api.booked[0][4] as { companions: unknown[] }).companions).toHaveLength(1)
    expect(await screen.findByText("Kim")).toBeTruthy()
  })

  it("leads on after booking, but only to a safe address and never when the link would be lost", async () => {
    const user = userEvent.setup()
    for (const [redirect, mail, left] of [["https://example.com/x", true, 1], ["javascript:alert(1)", true, 0], ["https://example.com/x", false, 0]] as const) {
      const api = new FakePublic()
      api.ticket = { ...api.ticket, redirect, mail, thanks: "Bis bald" }
      const leave = vi.fn()
      history.replaceState(null, "", "/b/ada/talk")
      const { unmount } = render(<Book api={api} leave={leave} />)
      await pickDay(user, api.slotsLeft[0])
      await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
      await user.type(screen.getByLabelText(w.yourName), "Gast")
      await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
      await user.click(screen.getByRole("button", { name: w.book }))
      expect(await screen.findByText("Bis bald")).toBeTruthy()
      expect(leave).toHaveBeenCalledTimes(left)
      expect(screen.queryByRole("link", { name: w.goOn }) !== null).toBe(redirect.startsWith("https"))
      unmount()
    }
  })

  it("keeps the picked length when the page is loaded again", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.shown = { ...api.shown, lengths: [30, 60] }
    visit(api, "/b/ada/talk")
    await user.click(await screen.findByRole("button", { name: w.minutes(60) }))
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    const state = history.state
    cleanup()
    history.replaceState(state, "", "/b/ada/talk")
    render(<Book api={api} />)
    await user.type(await screen.findByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    await user.click(screen.getByRole("button", { name: w.book }))
    await waitFor(() => expect(api.booked[0]?.[4]).toMatchObject({ minutes: 60 }))
    // The answer is about 30 minutes, so an earlier try must have worked.
    expect(await screen.findByText(w.bookedBefore)).toBeTruthy()
  })

  it("keeps what guests wrote about the place out of links to other calendars", () => {
    const ticket = { ...new FakePublic().ticket, location: "040 123456", placeByGuest: true }
    expect(calendarLinks(ticket).some(({ url }) => url.includes("123456"))).toBe(false)
  })

  it("fills in the event at other calendars", () => {
    const ticket = { ...new FakePublic().ticket, title: "A & B", location: "Raum 1", start: "2026-12-24T09:00:00Z", end: "2026-12-24T09:30:00Z" }
    const [google, outlook, office] = calendarLinks(ticket).map(({ url }) => new URL(url))
    expect(google.searchParams.get("dates")).toBe("20261224T090000Z/20261224T093000Z")
    expect([google.searchParams.get("text"), google.searchParams.get("location")]).toEqual(["A & B · Ada", "Raum 1"])
    expect([outlook.host, office.host]).toEqual(["outlook.live.com", "outlook.office.com"])
    expect(outlook.searchParams.get("startdt")).toBe("2026-12-24T09:00:00.000Z")
    expect(outlook.search).not.toContain("+")
    expect([google, outlook, office].some(({ href }) => href.includes("gast"))).toBe(false)
  })

  it("moves and cancels a booking", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    visit(api, "/b#secret")
    await user.click(await screen.findByRole("button", { name: w.move }))
    await pickDay(user, api.slotsLeft[2])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[2], visitor.tz)) }))
    expect(api.ticket.start, "only after a second look").toBe(api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: w.moveHere }))
    expect(await screen.findByText(longDay(inTz(api.slotsLeft[2], visitor.tz)))).toBeTruthy()
    await user.click(screen.getByRole("button", { name: w.cancelBooking }))
    await user.click(screen.getByRole("button", { name: w.cancelBooking }))
    expect(await screen.findByRole("heading", { name: w.wasCancelled })).toBeTruthy()
    expect(screen.queryByRole("button", { name: w.move })).toBeNull()
  })

  it("asks again with the same key when no answer came", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    const keys: unknown[] = []
    const book = api.book.bind(api)
    api.book = async (...all) => (keys.push(all[5]), book(...all))
    visit(api, "/b/ada/talk")
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    api.refuse = new PublicError("unreachable")
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(await screen.findByText(w.noAnswer)).toBeTruthy()
    api.refuse = undefined
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(await screen.findByRole("heading", { name: w.done })).toBeTruthy()
    expect(new Set(keys).size).toBe(1)
  })

  it("says so when an earlier try had worked with another time", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.ticket = { ...api.ticket, start: api.slotsLeft[1] }
    visit(api, "/b/ada/talk")
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    await user.type(screen.getByLabelText(w.yourName), "Gast")
    await user.type(screen.getByLabelText(w.yourEmail), "gast@example.com")
    await user.click(screen.getByRole("button", { name: w.book }))
    expect(await screen.findByText(w.bookedBefore)).toBeTruthy()
  })

  it("goes back from the form to the times", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    visit(api, "/b/ada/talk")
    await pickDay(user, api.slotsLeft[0])
    await user.click(await screen.findByRole("button", { name: formatTime(inTz(api.slotsLeft[0], visitor.tz)) }))
    act(() => history.back())
    await waitFor(() => expect(screen.queryByLabelText(w.yourName)).toBeNull())
    expect(location.pathname).toBe("/b/ada/talk")
  })

  it("sends people to the host when only they can change it", async () => {
    const user = userEvent.setup()
    const api = new FakePublic()
    api.cancel = async () => Promise.reject(new PublicError("refused"))
    visit(api, "/b#secret")
    await user.click(await screen.findByRole("button", { name: w.cancelBooking }))
    await user.click(screen.getByRole("button", { name: w.cancelBooking }))
    expect(await screen.findByText(w.askHost("Ada"))).toBeTruthy()
  })

  it("says that a running event is not over", async () => {
    const api = new FakePublic()
    api.ticket = { ...api.ticket, start: new Date(Date.now() - 600_000).toISOString(), end: new Date(Date.now() + 600_000).toISOString() }
    visit(api, "/b#secret")
    expect(await screen.findByRole("heading", { name: w.done })).toBeTruthy()
    expect(screen.queryByRole("button", { name: w.move })).toBeNull()
  })

  it("says when there is nothing", async () => {
    visit(new FakePublic(), "/b/nobody")
    expect(await screen.findByRole("heading", { name: w.notFound })).toBeTruthy()
    act(() => {
      history.replaceState(null, "", "/b#wrong")
      dispatchEvent(new Event("hashchange"))
    })
    expect(await screen.findByRole("heading", { name: w.notFound })).toBeTruthy()
  })

  it("does not look for ever when nothing is free", async () => {
    const api = new FakePublic()
    api.slotsLeft = []
    visit(api, "/b/ada/talk")
    expect(await screen.findByText(w.noneInMonth)).toBeTruthy()
    expect(api.asked).toHaveLength(4)
  })

  it("asks for a little more than the month, because of the zones", () => {
    expect(rangeOf("2026-12")).toEqual({ from: "2026-11-24T00:00:00.000Z", to: "2027-01-08T00:00:00.000Z" })
  })

  it("writes a calendar file others can read", () => {
    const text = icsOf({ ...new FakePublic().ticket, title: "A; B, C", location: "ä".repeat(80), start: "2026-12-24T09:00:00Z", end: "2026-12-24T09:30:00Z" }, 0)
    expect(text).toContain("DTSTART:20261224T090000Z\r\nDTEND:20261224T093000Z\r\nSUMMARY:A\\; B\\, C · Ada\r\n")
    expect(text.split("\r\n").every((line) => new TextEncoder().encode(line).length <= 75)).toBe(true)
    expect(text.replaceAll("\r\n ", "")).toContain(`LOCATION:${"ä".repeat(80)}`)
  })
})
vi.setConfig({ testTimeout: 15_000 })
