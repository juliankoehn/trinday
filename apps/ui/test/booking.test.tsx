import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { App } from "../src/App"
import type { Booking, Offer, Ticket, Visitor } from "../src/booking/api"
import { another, isSlug, slugOf, tidy } from "../src/booking/hours"
import { inTz, longDay, w } from "../src/booking/words"
import { type PublicApi, PublicError, type Range } from "../src/book/api"
import * as i18n from "../src/i18n"
import { dayName } from "../src/booking/Schedules"
import { Book } from "../src/book/Book"
import { icsOf } from "../src/book/ics"
import { rangeOf } from "../src/book/Slots"
import { formatTime, t } from "../src/i18n"
import { FakeApi, HOME } from "./fake-api"

beforeEach(() => localStorage.clear())

const visitor: Visitor = { name: "Gast", email: "gast@example.com", notes: "Hallo", tz: "Europe/Berlin" }
const offer: Offer = { id: "o1", slug: "talk", title: "Gespräch", description: "", location: "", minutes: 30, step: 30, before: 0, after: 0, notice: 0, ahead: 60, perDay: null, confirm: false, active: true, scheduleId: "s1", calendarId: HOME }
const inDays = (n: number, hour = 10) => {
  const at = new Date(Date.now() + n * 86_400_000)
  at.setUTCHours(hour, 0, 0, 0)
  return at.toISOString().replace(".000", "")
}
const booking = (id: string, over: Partial<Booking> = {}): Booking => ({ id, offerId: "o1", title: "Gespräch", visitor, status: "accepted", reason: "", start: inDays(3), end: inDays(3, 11), eventId: null, undelivered: false, answer: null, said: "", ...over })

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
    expect(await screen.findByRole("heading", { name: w.newOffer })).toBeTruthy()
    expect(location.pathname).toBe("/bookings/offers/new")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.setup.offers).toHaveLength(1))
    expect(api.setup.offers[0]).toMatchObject({ slug: slugOf(w.firstOffer), calendarId: HOME, scheduleId: "s1", minutes: 30, active: true })
    expect(location.pathname).toBe("/bookings/offers")
  })

  it("edits, switches off and deletes a booking type", async () => {
    const user = userEvent.setup()
    const api = prepared()
    open(api, "/bookings/offers/o1")
    const title = await screen.findByLabelText(w.title)
    await user.clear(title)
    await user.type(title, "Beratung")
    await user.click(screen.getByRole("button", { name: "45" }))
    await user.click(screen.getByRole("switch", { name: w.confirm }))
    await user.click(screen.getByRole("button", { name: w.save }))
    // A link that is out there stays.
    await waitFor(() => expect(api.setup.offers[0]).toMatchObject({ title: "Beratung", slug: "talk", minutes: 45, confirm: true }))
    await user.click(await screen.findByRole("switch", { name: w.activeName("Beratung") }))
    await waitFor(() => expect(api.setup.offers[0].active).toBe(false))
    await user.click(screen.getByRole("button", { name: /^Beratung/ }))
    await user.click(screen.getByRole("button", { name: w.remove }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: t.delete }))
    await waitFor(() => expect(api.setup.offers).toHaveLength(0))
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
    expect(within(await screen.findByRole("region", { name: w.past })).getAllByRole("listitem")).toHaveLength(2)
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

  it("shows what came back by mail", async () => {
    const api = prepared()
    api.setup.bookings = [booking("b1", { answer: "accepted", said: "Darf mein Kollege mit?" }), booking("b2", { undelivered: true })]
    open(api, "/bookings/list")
    expect(await screen.findByText(w.answers.accepted)).toBeTruthy()
    expect(screen.getByText("Darf mein Kollege mit?")).toBeTruthy()
    expect(screen.getByText(w.undelivered)).toBeTruthy()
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
  ticket: Ticket = { id: "t1", host: "Ada", title: "Gespräch", location: "https://meet.example.com/x", start: this.slotsLeft[0], end: inDays(3, 10), status: "accepted", reason: "", visitor, handle: "ada", slug: "talk", confirm: false, mail: true }
  refuse?: PublicError
  booked: unknown[][] = []
  key = "secret"
  shown = { slug: "talk", title: "Gespräch", description: "Kurz", location: "", online: true, minutes: 30, confirm: false }
  async page(handle: string) {
    if (handle !== "ada") throw new PublicError("notFound")
    return { name: "Ada", offers: [this.shown] }
  }
  async free(_: string, __: string, range: Range) {
    return { name: "Ada", offer: this.shown, slots: await this.slots("", range) }
  }
  async slots(_: string, range: Range) {
    this.asked.push(range)
    return this.slotsLeft.filter((slot) => slot >= range.from && slot < range.to)
  }
  async book(...all: unknown[]) {
    if (this.refuse) throw this.refuse
    this.booked.push(all)
    this.key = all[4] as string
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
    expect(api.booked).toEqual([["ada", "talk", api.slotsLeft[1], { name: "Gast", email: "gast@example.com", notes: "", tz: "Europe/Berlin", lang: navigator.language }, expect.stringMatching(/^[0-9a-f]{64}$/)]])
    expect(location.pathname + location.hash).toBe(`/b#${api.key}`)
    expect(screen.getByText(w.keepMail(visitor.email))).toBeTruthy()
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
    api.book = async (...all) => (keys.push(all[4]), book(...all))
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
