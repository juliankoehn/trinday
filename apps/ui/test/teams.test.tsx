import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { App } from "../src/App"
import type { Offer, Ticket } from "../src/booking/api"
import { forEveryone, keepInvitation, newWho, type Role, turnOf, withTurn } from "../src/booking/team"
import { JoinTeam } from "../src/booking/JoinTeam"
import { w } from "../src/booking/words"
import { Summary } from "../src/book/Summary"
import { Picker } from "../src/book/Picker"
import { parse, pathOf } from "../src/route"
import { t } from "../src/i18n"
import type { Store } from "../src/store"
import { FakeApi } from "./fake-api"

beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
})

const PEOPLE = [
  { id: "u1", name: "Ada", you: true, problems: [], calls: [] },
  { id: "u2", name: "Ben", you: false, problems: ["hours" as const], calls: ["meet" as const] },
]
const offer: Omit<Offer, "who"> = { id: "o1", slug: "talk", title: "Beratung", description: "", places: [], minutes: 30, lengths: [], step: 30, before: 0, after: 0, notice: 0, ahead: 60, firstDay: null, lastDay: null, perDay: null, perWeek: null, perGuest: null, notes: "optional", questions: [], eventTitle: "", thanks: "", redirect: "", confirm: false, active: true, scheduleId: "00000000-0000-0000-0000-000000000000", calendarId: null }
const visitor = { name: "Gast", email: "gast@example.com", notes: "", tz: "Europe/Berlin" }
const soon = (hour: number) => new Date(new Date(Date.now() + 3 * 86_400_000).setUTCHours(hour, 0, 0, 0)).toISOString()

async function prepared(role: Role = "admin") {
  const api = new FakeApi()
  api.setup.teams = true
  api.setup.schedules = [{ id: "s1", name: "Arbeitszeit", tz: "Europe/Berlin", home: "", weekly: [[], [], [], [], [], [], []], days: {} }]
  await api.foundTeam("ws", "Studio Nord", "Ada")
  Object.assign(api.view!, { role, members: PEOPLE.map(({ id, name, you }) => ({ id, name, you, email: `${name}@example.org`, role: you ? role : role === "admin" ? "member" : "admin" })) })
  Object.assign(api.shared!, { team: { id: "t1", name: "Studio Nord", role }, page: { handle: "studio", lang: "de" }, people: PEOPLE, offers: [{ offer, who: newWho(PEOPLE) }] })
  return api
}
const open = (api: FakeApi, path: string) => {
  history.replaceState(null, "", path)
  render(<App api={api} />)
  return userEvent.setup()
}
const pick = async (user: ReturnType<typeof userEvent.setup>, label: string, option: string) => {
  await user.click(await screen.findByRole("combobox", { name: label }))
  await user.click(await screen.findByRole("option", { name: option }))
}

describe("who takes turns", () => {
  it("keeps what differs when everyone takes part", () => {
    const all = forEveryone(withTurn(newWho(PEOPLE), "u2", { share: 50 }), PEOPLE, true)
    expect(all.hosts).toEqual([{ id: "u2", priority: "normal", share: 50 }])
    expect(turnOf(all, "u1")).toEqual({ id: "u1", priority: "normal", share: 100 })
    expect(withTurn(all, "u2", { share: 100 }).hosts).toEqual([])
    expect(forEveryone(all, PEOPLE, false).hosts.map(({ share }) => share)).toEqual([100, 50])
  })
  it("has addresses of its own", () => {
    for (const path of ["/bookings/team/t1/offers/o1/times", "/bookings/team/t1/people", "/bookings/team/new/offers", "/bookings/offers/o1"]) expect(pathOf(parse(path))).toBe(path)
    expect(parse("/bookings/people")).toEqual({ area: "bookings", tab: "offers" })
  })
})

describe("teams", () => {
  it("stay hidden where the server has none", async () => {
    const api = new FakeApi()
    open(api, "/bookings")
    await screen.findByLabelText(w.pageName)
    expect(screen.queryByRole("combobox", { name: w.team.which })).toBeNull()
  })

  it("are founded and get a page", async () => {
    const api = new FakeApi()
    api.setup.teams = true
    const user = open(api, "/bookings")
    await pick(user, w.team.which, w.team.create)
    await user.click(await screen.findByRole("button", { name: w.team.createButton }))
    expect((await screen.findByText(w.nameMissing)).getAttribute("role")).toBe("alert")
    await user.type(screen.getByLabelText(w.team.name, { exact: false }), "Studio Nord")
    await user.type(screen.getByLabelText(w.pageName, { exact: false }), "Ada")
    await user.click(screen.getByRole("button", { name: w.team.createButton }))
    expect((await screen.findByLabelText<HTMLInputElement>(w.handle)).value).toBe("studio-nord")
    expect(location.pathname).toBe("/bookings/team/t1/page")
    await user.click(screen.getByRole("button", { name: w.startButton }))
    await waitFor(() => expect(api.shared!.page?.handle).toBe("studio-nord"))
    expect(await screen.findByRole("button", { name: w.tabs.offers })).toBeTruthy()
  })

  it("share out a booking type by rules", async () => {
    const api = await prepared()
    const user = open(api, "/bookings/team/t1/offers/o1/times")
    expect(await screen.findByText(w.team.problems.hours)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: new RegExp(`^${w.team.rules}`) }))
    await pick(user, w.team.priority("Ben"), w.team.priorities.high)
    await user.click(screen.getByRole("button", { name: t.less1(w.team.share("Ada")) }))
    await pick(user, w.team.moving, w.team.movings.anew)
    await pick(user, w.team.perDay, "4")
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.shared!.offers[0]).toMatchObject({ offer: { perDay: 4 }, who: { everyone: false, moving: "anew", hosts: [{ id: "u1", share: 90 }, { id: "u2", priority: "high" }] } }))
    expect(api.shared!.offers[0].offer).not.toHaveProperty("who")
    expect(api.bookingCommands, "nothing of it is the user's own").toEqual([])
    await waitFor(() => expect(api.teamPreviews.at(-1)?.who.moving).toBe("anew"))
    // Without anyone it cannot be booked.
    screen.getByRole("checkbox", { name: "Ada" }).focus()
    await user.keyboard(" ")
    await user.click(screen.getByRole("checkbox", { name: "Ben" }))
    await user.click(screen.getByRole("button", { name: w.save }))
    expect((await screen.findByText(w.team.nobodyPicked)).getAttribute("role")).toBe("alert")
    await user.click(screen.getByRole("switch", { name: w.team.everyone }))
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.shared!.offers[0].who).toMatchObject({ everyone: true }))
  })

  it("say who cannot make the link of a call", async () => {
    const api = await prepared()
    api.shared!.offers = [{ offer: { ...offer, places: [{ id: "p", kind: "meet", text: "" }] }, who: newWho(PEOPLE) }]
    open(api, "/bookings/team/t1/offers/o1/times")
    expect(await screen.findByText(w.team.noCall(t.services.meet))).toBeTruthy()
  })

  it("leave out someone who is gone when a booking type is saved", async () => {
    const api = await prepared()
    api.shared!.people = [PEOPLE[0]]
    const user = open(api, "/bookings/team/t1/offers")
    await user.click(await screen.findByRole("switch", { name: w.activeName("Beratung") }))
    await waitFor(() => expect(api.shared!.offers[0].offer.active).toBe(false))
    expect(api.shared!.offers[0].who.hosts.map(({ id }) => id)).toEqual(["u1"])
  })

  it("let everyone choose their own hours and calendar", async () => {
    const api = await prepared("member")
    const user = open(api, "/bookings/team/t1/people")
    await pick(user, w.schedule, "Arbeitszeit")
    await waitFor(() => expect(api.shared!.seat.scheduleId).toBe("s1"))
    await user.click(screen.getByRole("combobox", { name: w.calendar }))
    await user.click((await screen.findAllByRole("option")).at(-1)!)
    await waitFor(() => expect(api.shared!.seat).toMatchObject({ scheduleId: "s1", calendarId: expect.any(String) }))
    // Everything else is up to the administrators.
    expect(screen.queryByRole("button", { name: w.team.invite })).toBeNull()
    expect(screen.queryByRole("button", { name: w.team.removeNamed("Ben") })).toBeNull()
    expect(screen.queryByRole("button", { name: w.tabs.page })).toBeNull()
    await user.click(screen.getByRole("button", { name: w.tabs.offers }))
    await screen.findByText("Beratung")
    expect(screen.queryByRole("switch")).toBeNull()
    expect(screen.queryByRole("button", { name: w.newOffer })).toBeNull()
  })

  it("invite, withdraw, change roles and remove", async () => {
    const api = await prepared()
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.invite }))
    const dialog = await screen.findByRole("dialog")
    await user.click(within(dialog).getByRole("button", { name: w.team.invite }))
    expect((await within(dialog).findByRole("alert")).textContent).toBe(w.emailWrong)
    await user.type(within(dialog).getByLabelText(w.yourEmail), "cleo@example.org")
    await user.click(within(dialog).getByRole("button", { name: w.team.invite }))
    await user.click(await within(dialog).findByRole("button", { name: w.copyLink }))
    expect(await navigator.clipboard.readText()).toBe("https://app.example.com/join#geheim")
    await user.click(within(dialog).getByRole("button", { name: w.team.close }))
    await user.click(await screen.findByRole("button", { name: w.team.withdraw }))
    await waitFor(() => expect(api.view!.invitations).toEqual([]))
    await pick(user, w.team.roleOf("Ada"), w.team.roles.member)
    expect(await screen.findByText(w.team.lastAdmin)).toBeTruthy()
    await pick(user, w.team.roleOf("Ben"), w.team.roles.admin)
    await waitFor(() => expect(api.view!.members[1].role).toBe("admin"))
    await user.click(screen.getByRole("button", { name: w.team.removeNamed("Ben") }))
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: w.team.remove }))
    await waitFor(() => expect(api.view!.members).toHaveLength(1))
  })

  it("keep the other team on screen when an answer comes late", async () => {
    const api = await prepared()
    const first = api.shared!
    const second = { ...structuredClone(first), team: { ...first.team, id: "t2", name: "Studio Süd" } }
    let answer = () => {}
    api.teamBooking = async (_, team, command) => {
      if (command) await new Promise<void>((done) => (answer = done))
      return structuredClone(team === "t2" ? second : first)
    }
    const user = open(api, "/bookings/team/t1/page")
    await user.click(await screen.findByRole("button", { name: w.save }))
    history.pushState(null, "", "/bookings/team/t2/page")
    act(() => void dispatchEvent(new PopStateEvent("popstate")))
    const name = await screen.findByDisplayValue("Studio Süd")
    await user.type(name, " neu")
    await act(async () => answer())
    expect(screen.getByDisplayValue("Studio Süd neu")).toBeTruthy()
  })

  it("send a calendar that takes no changes no further", async () => {
    const api = await prepared()
    api.shared!.seat = { scheduleId: null, calendarId: "gone" }
    const user = open(api, "/bookings/team/t1/people")
    await pick(user, w.schedule, "Arbeitszeit")
    await waitFor(() => expect(api.teamCommands).toContainEqual({ action: "sit", scheduleId: "s1", calendarId: null }))
  })

  it("show who has a booking, and answer for them", async () => {
    const api = await prepared()
    const one = { id: "b1", offerId: "o1", title: "Beratung", visitor, status: "pending" as const, reason: "", start: soon(10), end: soon(11), eventId: null, undelivered: false, answer: null, said: "", place: "", placeByGuest: false, answers: [], teamId: "t1", host: "Ben" }
    api.shared!.bookings = [one]
    const user = open(api, "/bookings/team/t1/list")
    expect(await screen.findByText(w.team.with("Ben"))).toBeTruthy()
    await user.click(screen.getByRole("button", { name: w.accept }))
    await waitFor(() => expect(api.shared!.bookings[0].status).toBe("accepted"))
  })

  it("say in the own list who took a booking over", async () => {
    const api = await prepared()
    api.setup.page = { handle: "ada", name: "Ada", ignored: [], notify: true, lang: "de" }
    api.setup.bookings = [{ id: "b2", offerId: null, title: "Beratung", visitor, status: "cancelled", reason: "", start: soon(10), end: soon(11), eventId: null, undelivered: false, answer: null, said: "", place: "", placeByGuest: false, answers: [], passedTo: "Ben" }]
    open(api, "/bookings/list")
    expect(await screen.findByText(w.team.passedTo("Ben"))).toBeTruthy()
  })

  it("send someone away who no longer belongs to one", async () => {
    const api = await prepared()
    open(api, "/bookings/team/other/offers")
    expect(await screen.findByText(w.team.gone)).toBeTruthy()
    expect(location.pathname).toBe("/bookings/offers")
  })
})

describe("an invitation", () => {
  const arrive = (key: string) => {
    history.replaceState(null, "", `/join#${key}`)
    keepInvitation()
    expect(location.pathname + location.hash, "the secret does not stay in the address").toBe("/bookings")
  }
  it("survives the sign-in and is accepted", async () => {
    const api = new FakeApi()
    api.setup.teams = true
    arrive("geheim")
    const user = open(api, "/bookings")
    const dialog = await screen.findByRole("dialog", { name: w.team.joinTitle("Studio Nord") })
    await user.type(within(dialog).getByLabelText(w.pageName, { exact: false }), "Cleo")
    await user.click(within(dialog).getByRole("button", { name: w.team.join }))
    expect(await screen.findByText(w.team.yours)).toBeTruthy()
    expect(location.pathname).toBe("/bookings/team/t1/people")
    expect(sessionStorage.getItem("join")).toBeNull()
  })
  it("says whose account joins", async () => {
    arrive("geheim")
    const store = { invitation: async () => ({ team: "Studio Nord" }) } as unknown as Store
    render(<JoinTeam store={store} email="cleo@example.org" onJoined={() => {}} onMessage={() => {}} />)
    expect(await screen.findByText(w.team.joinAs("cleo@example.org"))).toBeTruthy()
  })
  it("says when it is used up", async () => {
    arrive("alt")
    open(new FakeApi(), "/bookings")
    expect(await screen.findByText(w.team.invitationGone)).toBeTruthy()
    expect(sessionStorage.getItem("join")).toBeNull()
  })
})

describe("the page of a team", () => {
  it("says who it is with", () => {
    const ticket: Ticket = { id: "b", host: "Studio Nord", with: "Ben", title: "Beratung", location: "", placeByGuest: false, start: soon(10), end: soon(11), status: "accepted", reason: "", visitor, handle: "studio", slug: "talk", confirm: false, mail: true, thanks: "", redirect: "" }
    render(<Summary ticket={ticket} zone="UTC" title="x" over={false} />)
    expect(screen.getByText("Beratung, Ben, Studio Nord")).toBeTruthy()
  })
  it("says when nobody can be booked", async () => {
    const load = async () => ({ name: "Studio Nord", offer: { ...offer, travel: undefined }, slots: [], nobody: true })
    render(<Picker load={load} onStart={() => {}} onBack={() => {}} />)
    expect(await screen.findByText(w.nobody)).toBeTruthy()
  })
})
