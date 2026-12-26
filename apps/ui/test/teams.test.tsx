import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { ApiError } from "../src/api"
import { App } from "../src/App"
import type { ExportFile } from "../src/shell"
import type { Offer, Ticket } from "../src/booking/api"
import { forEveryone, keepInvitation, newWho, type Role, turnOf, withTurn } from "../src/booking/team"
import { JoinTeam } from "../src/booking/JoinTeam"
import { w } from "../src/booking/words"
import { Summary } from "../src/book/Summary"
import { Picker } from "../src/book/Picker"
import { parse, pathOf } from "../src/route"
import { lang, t } from "../src/i18n"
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
    expect(screen.queryByRole("group", { name: w.team.which })).toBeNull()
  })

  it("are founded and get a page", async () => {
    const api = new FakeApi()
    api.setup.teams = true
    const user = open(api, "/bookings")
    expect(await screen.findByText(w.team.pitch)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: w.team.create }))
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

  it("say whose bookings are on screen", async () => {
    const api = await prepared()
    const user = open(api, "/bookings/team/t1/offers")
    expect(await screen.findByText(w.team.together("Ben"))).toBeTruthy()
    const spaces = within(screen.getByRole("group", { name: w.team.which }))
    expect(spaces.getByRole("button", { name: "Studio Nord" }).getAttribute("aria-current")).toBe("true")
    expect(screen.queryByRole("button", { name: w.team.inviteFirst })).toBeNull()
    await user.click(spaces.getByRole("button", { name: w.team.personal }))
    expect(await screen.findByText(w.team.onlyYou)).toBeTruthy()
    expect(location.pathname).toBe("/bookings/offers")
    expect(spaces.getByRole("button", { name: w.team.personal }).getAttribute("aria-current")).toBe("true")
    expect(spaces.getByRole("button", { name: "Studio Nord" }).getAttribute("aria-current")).toBeNull()
  })

  it("say when nobody new can book", async () => {
    const api = await prepared()
    Object.assign(api.shared!, { paused: true })
    api.plan = { ...api.plan, plan: "personal" }
    const user = open(api, "/bookings/team/t1/offers")
    expect(await screen.findByText(w.team.paused)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: t.planEnd.look }))
    expect(location.pathname).toBe("/bookings/team/t1/plan")
  })

  it("tell members too, who cannot change it", async () => {
    const api = await prepared("member")
    Object.assign(api.shared!, { paused: true })
    open(api, "/bookings/team/t1/offers")
    expect(await screen.findByText(w.team.pausedMember)).toBeTruthy()
    expect(screen.queryByRole("button", { name: t.planEnd.look })).toBeNull()
  })

  it("lead someone who is alone to the members", async () => {
    const api = await prepared()
    api.shared!.people = [PEOPLE[0]]
    const user = open(api, "/bookings/team/t1/offers")
    await user.click(await screen.findByRole("button", { name: w.team.inviteFirst }))
    expect(location.pathname).toBe("/bookings/team/t1/people")
    expect(await screen.findByRole("button", { name: w.team.invite })).toBeTruthy()
  })

  it("name the team in the editor of a booking type", async () => {
    open(await prepared(), "/bookings/team/t1/offers/o1")
    await screen.findAllByRole("heading", { name: "Beratung" })
    expect(screen.getAllByText("Studio Nord").some((one) => one.closest("header"))).toBe(true)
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

  it("have people who are always there", async () => {
    const api = await prepared()
    api.shared!.offers = [{ offer: { ...offer, places: [{ id: "p", kind: "meet", text: "" }] }, who: newWho([PEOPLE[0], { ...PEOPLE[1], problems: [] }]) }]
    api.shared!.people = [PEOPLE[0], { ...PEOPLE[1], problems: [] }]
    const user = open(api, "/bookings/team/t1/offers/o1/times")
    expect(await screen.findByText(w.team.whoText)).toBeTruthy()
    await pick(user, w.team.partOf("Ben"), w.team.parts.always)
    expect(screen.getByText(w.team.whoMixed)).toBeTruthy()
    // Ben makes the link for both.
    expect(screen.queryByText(w.team.noCall(t.services.meet))).toBeNull()
    await user.click(screen.getByRole("button", { name: new RegExp(`^${w.team.rules}`) }))
    expect(screen.queryByRole("group", { name: "Ben" })).toBeNull()
    expect(screen.getByRole("group", { name: "Ada" })).toBeTruthy()
    await pick(user, w.team.partOf("Ada"), w.team.parts.always)
    expect(screen.getByText(w.team.whoAlways)).toBeTruthy()
    expect(screen.queryByRole("combobox", { name: w.team.moving })).toBeNull()
    await user.click(screen.getByRole("button", { name: w.save }))
    await waitFor(() => expect(api.shared!.offers[0].who.hosts).toMatchObject([{ id: "u1", always: true }, { id: "u2", always: true }]))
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
    const farewell = await screen.findByRole("dialog", { name: w.team.removeTitle })
    await waitFor(() => expect(within(farewell).getByRole<HTMLButtonElement>("button", { name: w.team.remove }).disabled).toBe(false))
    await user.click(within(farewell).getByRole("button", { name: w.team.remove }))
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

  const booked = (id: string, host: "Ada" | "Ben", rest = {}) => ({ id, offerId: "o1", title: "Beratung", visitor: { ...visitor, name: `Gast ${id}` }, status: "accepted" as const, reason: "", start: soon(10), end: soon(11), eventId: null, undelivered: false, answer: null, said: "", place: "", placeByGuest: false, answers: [], teamId: "t1", host, hostId: host === "Ada" ? "u1" : "u2", ...rest })
  const sent = (api: FakeApi) => api.teamCommands.at(-1)

  it("hand a booking over to someone who is free", async () => {
    const api = await prepared()
    api.shared!.bookings = [booked("b1", "Ben"), booked("b2", "Ben", { start: "2020-01-01T10:00:00Z", end: "2020-01-01T11:00:00Z" }), booked("b3", "Ben", { offerId: null })]
    api.free.b1 = { people: [{ id: "u1", name: "Ada" }] }
    const user = open(api, "/bookings/team/t1/list")
    // Not the one that is over, nor the one whose booking type is gone.
    await user.click(await screen.findByRole("button", { name: /Gast b3/ }))
    expect(screen.queryByRole("button", { name: w.team.handOver })).toBeNull()
    await user.click(screen.getByRole("button", { name: /Gast b1/ }))
    await user.click(await screen.findByRole("button", { name: w.team.handOver }))
    const dialog = await screen.findByRole("dialog", { name: w.team.handOverTitle })
    expect((await within(dialog).findByRole("combobox", { name: w.team.takesOver })).textContent).toContain("Ada")
    await user.click(within(dialog).getByRole("button", { name: w.team.handOver }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(sent(api)).toEqual({ action: "handOver", id: "b1", to: "u1" })
    expect(await screen.findByText(w.team.with("Ada"))).toBeTruthy()
  })

  it("hand over the place of one of several people", async () => {
    const api = await prepared()
    api.shared!.bookings = [{ ...booked("b1", "Ada"), mates: [{ id: "b2", hostId: "u2", host: "Ben" }] }]
    api.shared!.people = [...PEOPLE, { ...PEOPLE[0], id: "u3", name: "Cleo", you: false }]
    api.free.b2 = { people: [{ id: "u3", name: "Cleo" }] }
    const user = open(api, "/bookings/team/t1/list")
    expect(await screen.findByText(w.team.with("Ada, Ben"))).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /Gast b1/ }))
    await user.click(await screen.findByRole("button", { name: w.team.handOver }))
    expect(await screen.findByText(w.team.nobodyFree)).toBeTruthy()
    await pick(user, w.team.givesAway, "Ben")
    const dialog = screen.getByRole("dialog")
    expect((await within(dialog).findByRole("combobox", { name: w.team.takesOver })).textContent).toContain("Cleo")
    await user.click(within(dialog).getByRole("button", { name: w.team.handOver }))
    await waitFor(() => expect(sent(api)).toEqual({ action: "handOver", id: "b2", to: "u3" }))
  })

  it("leave the answer to whoever leads", async () => {
    const api = await prepared("member")
    api.shared!.bookings = [booked("b2", "Ada", { status: "pending", leadId: "b1", mates: [{ id: "b1", hostId: "u2", host: "Ben" }] })]
    const user = open(api, "/bookings/team/t1/list")
    await user.click(await screen.findByRole("button", { name: /Gast b2/ }))
    expect(await screen.findByText(w.team.ledBy("Ben"))).toBeTruthy()
    expect(screen.queryByRole("button", { name: w.accept })).toBeNull()
    expect(screen.queryByRole("button", { name: w.decline })).toBeNull()
  })

  it("go on without someone who is removed", async () => {
    const api = await prepared()
    api.shared!.bookings = [{ ...booked("b1", "Ada"), mates: [{ id: "b2", hostId: "u2", host: "Ben" }] }]
    api.free.b2 = { goesOn: true }
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.removeNamed("Ben") }))
    const dialog = await screen.findByRole("dialog", { name: w.team.removeTitle })
    await user.click(await within(dialog).findByRole("combobox", { name: w.team.whatWith("Gast b1") }))
    // Calling it off would do so for Ada too.
    expect((await screen.findAllByRole("option")).map((one) => one.textContent)).toEqual([w.team.goOnWithout("Ben")])
    await user.keyboard("{Escape}")
    await user.click(within(dialog).getByRole("button", { name: w.team.remove }))
    await waitFor(() => expect(sent(api)).toEqual({ action: "remove", id: "u2", open: [{ action: "goOn", id: "b2" }] }))
  })

  it("say when nobody else is free", async () => {
    const api = await prepared()
    api.shared!.bookings = [booked("b1", "Ben")]
    const user = open(api, "/bookings/team/t1/list")
    await user.click(await screen.findByRole("button", { name: /Gast b1/ }))
    await user.click(await screen.findByRole("button", { name: w.team.handOver }))
    expect(await screen.findByText(w.team.nobodyFree)).toBeTruthy()
    expect(within(screen.getByRole("dialog")).queryByRole("button", { name: w.team.handOver })).toBeNull()
  })

  it("ask what happens to the bookings of someone who is removed", async () => {
    const api = await prepared()
    api.shared!.bookings = [booked("b1", "Ben"), booked("b2", "Ben"), booked("b3", "Ben"), booked("b4", "Ben"), booked("b5", "Ada")]
    api.free = { b1: { someone: true, people: [{ id: "u1", name: "Ada" }] }, b2: { people: [{ id: "u1", name: "Ada" }] }, b4: { fixed: true } }
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.removeNamed("Ben") }))
    const dialog = await screen.findByRole("dialog", { name: w.team.removeTitle })
    const choice = async (id: string) => (await within(dialog).findByRole("combobox", { name: w.team.whatWith(`Gast ${id}`) })).textContent
    expect(await choice("b1")).toContain(w.team.whoseTurn)
    expect(await choice("b2")).toContain("Ada")
    expect(await choice("b3")).toContain(w.cancelBooking)
    expect(within(dialog).getByText(w.team.staysWith("Ben"))).toBeTruthy()
    expect(within(dialog).queryByText(/Gast b5/)).toBeNull()
    await pick(user, w.team.whatWith("Gast b2"), w.cancelBooking)
    await user.click(within(dialog).getByRole("button", { name: w.team.remove }))
    await waitFor(() => expect(sent(api)).toEqual({ action: "remove", id: "u2", open: [{ action: "handOver", id: "b1" }, { action: "cancel", id: "b2" }, { action: "cancel", id: "b3" }] }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })

  it("show a booking that came in while someone is removed", async () => {
    const api = await prepared()
    api.shared!.bookings = [booked("b1", "Ben")]
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.removeNamed("Ben") }))
    const dialog = await screen.findByRole("dialog", { name: w.team.removeTitle })
    await within(dialog).findByRole("combobox", { name: w.team.whatWith("Gast b1") })
    api.shared!.bookings = [booked("b1", "Ben"), booked("b2", "Ben")]
    api.team = async () => {
      throw new ApiError("stale")
    }
    await user.click(within(dialog).getByRole("button", { name: w.team.remove }))
    expect(await within(dialog).findByRole("combobox", { name: w.team.whatWith("Gast b2") })).toBeTruthy()
    expect(within(dialog).getByText(w.team.changedMeanwhile)).toBeTruthy()
  })

  it("let a member leave, who does not learn who is free", async () => {
    const api = await prepared("member")
    api.shared!.bookings = [booked("b1", "Ada")]
    api.free.b1 = { someone: true }
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.leave }))
    const dialog = await screen.findByRole("dialog", { name: w.team.leaveTitle })
    await user.click(await within(dialog).findByRole("combobox", { name: w.team.whatWith("Gast b1") }))
    expect((await screen.findAllByRole("option")).map((one) => one.textContent)).toEqual([w.team.whoseTurn, w.cancelBooking])
    await user.keyboard("{Escape}")
    await user.click(within(dialog).getByRole("button", { name: w.team.leave }))
    expect(await screen.findByText(w.team.left)).toBeTruthy()
    expect(sent(api)).toEqual({ action: "leave", open: [{ action: "handOver", id: "b1" }] })
    expect(location.pathname).toBe("/bookings/offers")
    expect(screen.queryByText(w.team.gone)).toBeNull()
  })

  it("keep whoever is the last to manage them", async () => {
    const api = await prepared()
    const user = open(api, "/bookings/team/t1/people")
    await user.click(await screen.findByRole("button", { name: w.team.leave }))
    expect(await screen.findByText(w.team.lastAdmin)).toBeTruthy()
    expect(screen.queryByRole("dialog")).toBeNull()
  })

  it("can be exported by whoever manages them", async () => {
    const api = await prepared()
    api.shared!.bookings = [booked("b1", "Ben")]
    const saved: [string, ExportFile[]][] = []
    history.replaceState(null, "", "/bookings/team/t1/page")
    render(<App api={api} shell={{ exports: { save: async (folder, files) => void saved.push([folder, files]) } }} />)
    await userEvent.setup().click(await screen.findByRole("button", { name: w.team.exportButton }))
    await waitFor(() => expect(saved).toHaveLength(1))
    const [[folder, [file]]] = saved
    expect([folder.startsWith("Studio Nord 20"), file.name]).toEqual([true, "team.json"])
    const all = JSON.parse(file.text)
    expect([all.members.map(({ name }: { name: string }) => name), all.offers.length, all.bookings[0].visitor.email]).toEqual([["Ada", "Ben"], 1, "gast@example.com"])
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
    const ticket: Ticket = { id: "b", host: "Studio Nord", with: "Ben", title: "Beratung", location: "", placeByGuest: false, start: soon(10), end: soon(11), status: "accepted", reason: "", visitor, handle: "studio", slug: "talk", confirm: false, companions: 0, mail: true, thanks: "", redirect: "" }
    render(<Summary ticket={ticket} zone="UTC" title="x" over={false} />)
    expect(screen.getByText("Beratung, Ben, Studio Nord")).toBeTruthy()
  })
  it("links to the privacy policy next to the button, if the server has one", async () => {
    const free = { name: "Studio Nord", offer: { ...offer, travel: undefined }, slots: [] }
    const { unmount } = render(<Picker load={async () => ({ ...free, privacy: { de: "https://example.org/datenschutz", en: "https://example.org/privacy" } })} start={soon(10)} onStart={() => {}} onBack={() => {}} />)
    expect((await screen.findByRole("link", { name: w.privacyLink })).getAttribute("href")).toBe(`https://example.org/${lang === "de" ? "datenschutz" : "privacy"}`)
    unmount()
    render(<Picker load={async () => free} start={soon(10)} onStart={() => {}} onBack={() => {}} />)
    expect(await screen.findByRole("button", { name: w.book })).toBeTruthy()
    expect(screen.queryByRole("link", { name: w.privacyLink })).toBeNull()
  })

  it("says when nobody can be booked", async () => {
    const load = async () => ({ name: "Studio Nord", offer: { ...offer, travel: undefined }, slots: [], nobody: true })
    render(<Picker load={load} onStart={() => {}} onBack={() => {}} />)
    expect(await screen.findByText(w.nobody)).toBeTruthy()
    expect(screen.queryByRole("combobox")).toBeNull()
  })
})
