import { cleanup, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, expect, test } from "vitest"
import { App } from "../src/App"
import type { Offer } from "../src/booking/api"
import { w } from "../src/booking/words"
import { t } from "../src/i18n"
import { FakeApi, HOME, SPORT } from "./fake-api"

const p = t.planEnd
const free = { buffers: false, travel: false, questions: false, teams: false, brand: false, syncedCalendars: 2, offers: 1 }
const full = { buffers: true, travel: true, questions: true, teams: true, brand: true, syncedCalendars: null, offers: null }
const inDays = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString()
const OFFER: Offer = {
  id: "", slug: "", title: "", description: "", places: [], minutes: 30, lengths: [], step: 30, before: 0, after: 0, notice: 0, ahead: 30, firstDay: null, lastDay: null,
  perDay: null, perWeek: null, perGuest: null, notes: "optional", questions: [], eventTitle: "", thanks: "", redirect: "", confirm: false, active: true, scheduleId: "s1", calendarId: HOME,
}
const offers: Offer[] = [{ ...OFFER, id: "talk", slug: "talk", title: "Talk" }, { ...OFFER, id: "visit", slug: "visit", title: "Visit" }, { ...OFFER, id: "long", slug: "long", title: "Long", after: 10 }]
const pausing = { offers: ["visit", "long"], copies: [] }
const fits = ["talk", "visit"]
let api: FakeApi
let user: ReturnType<typeof userEvent.setup>

beforeEach(() => {
  localStorage.clear()
  api = new FakeApi()
  api.setup.page = { handle: "ada", name: "Ada", ignored: [], notify: true, lang: "de" }
  api.setup.schedules = [{ id: "s1", name: "Arbeitszeit", tz: "Europe/Berlin", home: "", weekly: [[], [], [], [], [], [], []], days: {} }]
  api.setup.offers = structuredClone(offers)
  user = userEvent.setup()
})
afterEach(cleanup)
const open = (path: string) => {
  history.replaceState(null, "", path)
  render(<App api={api} />)
}

test("what goes on is chosen before the plan ends", async () => {
  api.plan = { plan: "pro", set: full, until: inDays(9), pausing, fits }
  open("/settings/plan")
  const group = within(await screen.findByRole("radiogroup", { name: p.offer }))
  expect(group.getByRole("radio", { name: "Talk" }).getAttribute("aria-checked")).toBe("true")
  expect(group.getByRole("radio", { name: "Long" }).getAttribute("aria-disabled") ?? String((group.getByRole("radio", { name: "Long" }) as HTMLButtonElement).disabled)).toBe("true")
  expect(group.getByText(p.needs(t.planBuffers))).toBeTruthy()
  await user.click(group.getByRole("radio", { name: "Visit" }))
  await waitFor(() => expect(group.getByRole("radio", { name: "Visit" }).getAttribute("aria-checked")).toBe("true"))
  expect(api.planChoices).toEqual([{ action: "keepOffer", id: "visit" }])
})

test("a plan that goes on says nothing about pausing", async () => {
  api.plan = { plan: "pro", set: full, until: null, pausing, fits }
  open("/settings/plan")
  await screen.findByRole("region", { name: t.planNames.pro })
  expect(screen.queryByRole("radiogroup", { name: p.offer })).toBeNull()
})

test("the end is announced once, from three days before", async () => {
  const until = inDays(2)
  api.plan = { plan: "pro", set: full, until, pausing, fits }
  open("/")
  const notice = within(await screen.findByRole("region", { name: /Your plan ends on/ }))
  expect(notice.getByText(/2 booking types pause/)).toBeTruthy()
  await user.click(notice.getByRole("button", { name: p.fine }))
  expect(screen.queryByRole("region", { name: /Your plan ends on/ })).toBeNull()
  cleanup()
  open("/bookings")
  await screen.findByText("Talk")
  expect(screen.queryByRole("region", { name: /Your plan ends on/ })).toBeNull()
})

test("it is not announced early, nor when nothing pauses", async () => {
  for (const plan of [{ until: inDays(5), pausing }, { until: inDays(1), pausing: { offers: [], copies: [] } }]) {
    api.plan = { plan: "pro", set: full, fits, ...plan }
    open("/bookings")
    await screen.findByText("Talk")
    expect(screen.queryByRole("region", { name: /Your plan ends on/ })).toBeNull()
    cleanup()
  }
})

test("paused booking types say why, and another one can take over", async () => {
  api.plan = { plan: "personal", set: free, paused: pausing, pausing, fits }
  open("/bookings")
  await waitFor(() => expect(screen.getAllByText(p.paused)).toHaveLength(2))
  expect(screen.getByText(w.pausedNeeds(t.planBuffers))).toBeTruthy()
  await user.click(screen.getByRole("button", { name: w.keepThis }))
  await waitFor(() => expect(api.planChoices).toEqual([{ action: "keepOffer", id: "visit" }]))
})

test("taking away what needs a plan asks first", async () => {
  api.plan = { plan: "personal", set: free, paused: pausing, pausing, fits }
  open("/bookings")
  await user.click(await screen.findByRole("button", { name: w.simplify }))
  const dialog = within(await screen.findByRole("alertdialog"))
  expect(api.bookingCommands).toEqual([])
  await user.click(dialog.getByRole("button", { name: w.simplifyYes }))
  await waitFor(() => expect(api.planChoices).toEqual([{ action: "keepOffer", id: "long" }]))
  expect(api.bookingCommands[0]).toMatchObject({ action: "saveOffer", offer: { id: "long", after: 0, questions: [] } })
})

test("two calendars that copy to each other are kept together", async () => {
  const third = "00000000-0000-4000-8000-000000000003"
  for (const [id, name] of [[SPORT, "Sport"], [third, "Work"]]) api.calendars.set(id, { id, name, color: "red", visible: true, version: 1 })
  api.mirrors = [{ target: SPORT, sources: [HOME], refused: 0 }, { target: HOME, sources: [SPORT], refused: 0 }, { target: third, sources: [HOME], refused: 0 }]
  const copies = { offers: [], copies: [{ source: HOME, target: third }] }
  api.plan = { plan: "personal", set: free, paused: copies, pausing: copies }
  open("/settings/plan")
  const group = within(await screen.findByRole("radiogroup", { name: p.copy }))
  expect(group.getAllByRole("radio")).toHaveLength(2)
  const home = api.calendars.get(HOME)!.name
  expect(group.getByRole("radio", { checked: true }).getAttribute("aria-label")).toMatch(/ and /)
  await user.click(group.getByRole("radio", { name: t.mirrorPair(home, "Work") }))
  await waitFor(() => expect(api.planChoices).toEqual([{ action: "keepCopy", source: HOME, target: third }]))
})
