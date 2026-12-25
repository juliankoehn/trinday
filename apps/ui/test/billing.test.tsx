import { cleanup, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { t } from "../src/i18n"
import { FakeApi } from "./fake-api"

const b = t.billing
const free = { buffers: false, travel: false, questions: false, teams: false, syncedCalendars: 2, offers: 1 }
const bought = { interval: "month" as const, seats: 1, until: "2030-02-01T10:00:00Z", ending: false, failed: false }
let api: FakeApi
let user: ReturnType<typeof userEvent.setup>
const leave = vi.hoisted(() => vi.fn())
vi.mock("../src/shell", async (load) => ({ ...(await load<object>()), goTo: leave }))

beforeEach(() => {
  localStorage.clear()
  api = new FakeApi()
  api.plan = { plan: "personal", set: free }
  user = userEvent.setup()
  leave.mockClear()
})
afterEach(cleanup)
const open = (path = "/settings/plan") => {
  history.replaceState(null, "", path)
  render(<App api={api} />)
}
const press = async (name: string) => user.click(await screen.findByRole("button", { name }))

test("a plan can be tried without paying", async () => {
  open()
  await press(b.try)
  expect(await screen.findByText(/until January 8, 2030/)).toBeTruthy()
  expect(screen.queryByRole("button", { name: b.try })).toBeNull()
  expect(api.billings.at(-1)).toEqual([undefined, { action: "try" }])
})

test("buying asks for the invoice address and goes on to the payment page", async () => {
  open()
  await user.click(await screen.findByRole("radio", { name: b.intervals.year }))
  expect(screen.getByText(/€60 a year/)).toBeTruthy()
  await press(b.buy("Pro"))
  const dialog = within(await screen.findByRole("dialog"))
  await user.click(dialog.getByRole("button", { name: b.pay }))
  expect(dialog.getByRole("alert").textContent).toBe(b.addressWrong)
  for (const [name, text] of [["company", "Studio Nord"], ["street", "Hafenweg 1"], ["postcode", "20457"], ["city", "Hamburg"], ["email", "Ada@Example.com"]] as const) await user.type(dialog.getByLabelText(b.fields[name]), text)
  await user.click(dialog.getByRole("button", { name: b.pay }))
  expect(dialog.getByRole("alert").textContent).toBe(b.businessMissing)
  await user.click(dialog.getByRole("checkbox", { name: b.business }))
  api.bill.url = "https://pay.example.com/1"
  await user.click(dialog.getByRole("button", { name: b.pay }))
  await waitFor(() => expect(leave).toHaveBeenCalledWith("https://pay.example.com/1"))
  expect(api.billings.at(-1)![1]).toEqual({ action: "buy", interval: "year", business: true, address: { company: "Studio Nord", street: "Hafenweg 1", postcode: "20457", city: "Hamburg", email: "ada@example.com" } })
})

test("coming back from paying asks the server once", async () => {
  Object.assign(api.bill, { plan: "pro", bought })
  open("/settings/plan?paid")
  expect(await screen.findByText(b.thanks)).toBeTruthy()
  expect(api.billings.filter(([, command]) => command?.action === "refresh")).toHaveLength(1)
  expect(location.search).toBe("")
})

test("cancelling says when it ends and can be undone", async () => {
  Object.assign(api.bill, { plan: "pro", bought: { ...bought, failed: true } })
  open()
  expect((await screen.findByText(b.unpaid)).getAttribute("role")).toBe("alert")
  await press(b.cancel)
  const dialog = within(await screen.findByRole("dialog"))
  expect(dialog.getByText(/February 1, 2030/)).toBeTruthy()
  await user.click(dialog.getByRole("button", { name: b.cancel }))
  await press(b.resume)
  expect(await screen.findByText(/Next payment on February 1, 2030/)).toBeTruthy()
})

test("whoever is in a paid team is not asked to buy", async () => {
  api.plan = { plan: "team", set: { ...free, teams: true } }
  open()
  await screen.findByRole("region", { name: "Team" })
  await waitFor(() => expect(api.billings.length).toBeGreaterThan(0))
  expect(screen.queryByRole("button", { name: b.buy("Pro") })).toBeNull()
})

test("a team pays for each member, and only administrators see it", async () => {
  api.setup.teams = true
  await api.foundTeam("ws", "Studio Nord", "Ada")
  Object.assign(api.bill, { offer: "team", price: { month: 1200, year: 12000 }, people: 3 })
  open("/bookings/team/t1/plan")
  expect(await screen.findByText(/3 members at €12 each: €36 a month/)).toBeTruthy()
  expect(api.billings[0][0]).toBe("t1")
  cleanup()
  api.view!.role = api.shared!.team.role = "member"
  open("/bookings/team/t1/plan")
  await screen.findByRole("button", { name: t.booking.tabs.people })
  expect(screen.queryByRole("button", { name: t.booking.tabs.plan })).toBeNull()
  expect(screen.queryByText(/€36/)).toBeNull()
})
