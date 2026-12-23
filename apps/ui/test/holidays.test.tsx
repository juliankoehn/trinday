import { cleanup, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { viewTz } from "../src/core"
import { now, setViewTz } from "../src/dates"
import { countries, guessPlace, holidaysOf } from "../src/holidays"
import { FakeApi } from "./fake-api"

const user = userEvent.setup()
let api: FakeApi

beforeEach(() => {
  localStorage.clear()
  vi.useFakeTimers({ now: new Date("2026-06-03T10:00:00Z"), toFake: ["Date"] })
  api = new FakeApi()
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  setViewTz(null)
})

const start = async () => {
  render(<App api={api} retryMs={20} />)
  await screen.findByRole("button", { name: "Persönlich" })
}
const save = (settings: object) => localStorage.setItem("settings", JSON.stringify(settings))
const data = async (code: string) => (await import(`../src/holidays/data/${code}.json`)).default
const titles = async (country: string, region: string, year = 2026) => holidaysOf({ country, region }, await data(country), [year]).map((event) => `${event.when.start.slice(5)} ${event.title}`)

test("the region decides, and the year does too", async () => {
  const nation = await titles("DE", "")
  expect(nation).toHaveLength(9)
  expect(nation).toContain("10-03 German Unity Day")
  const bavaria = await titles("DE", "BY")
  expect(bavaria).toContain("06-04 Corpus Christi")
  expect(nation.join()).not.toContain("Corpus Christi")
  expect((await titles("DE", "BE")).join()).toContain("Women's Day")
  expect((await titles("DE", "BE", 2020)).join()).toMatch(/05-08/)
  expect((await titles("DE", "BE", 2026)).join()).not.toMatch(/05-08/)
  expect(await titles("DE", "", 2019)).toEqual([])
})

test("the last year still has its holidays", async () => {
  expect((await titles("DE", "", 2040)).length).toBe(9)
})

test("nearly every country is there, and the time zone tells where the user is", () => {
  expect(countries.length).toBeGreaterThan(240)
  expect(guessPlace("Europe/Vienna", "en-US")).toEqual({ country: "AT", region: "" })
  expect(guessPlace("UTC", "de-CH")).toEqual({ country: "CH", region: "" })
  expect(guessPlace("UTC", "de")).toBeNull()
})

test("a holiday shows its details, cannot be changed and is never sent", async () => {
  save({ place: { country: "DE", region: "BY" } })
  await start()
  const shown = await screen.findByRole("button", { name: /^Corpus Christi/ })
  await user.click(shown)
  const details = within(await screen.findByRole("dialog", { name: "Details" }))
  details.getByText("Germany")
  expect(details.queryByRole("button")).toBeNull()
  await user.keyboard("{Escape}")
  shown.focus()
  await user.keyboard("{Delete}")
  await screen.findAllByText("You can only read this calendar.")
  expect(screen.queryByRole("alertdialog")).toBeNull()
  await user.pointer({ keys: "[MouseRight]", target: shown })
  await screen.findByRole("menuitem", { name: "Details" })
  expect(screen.queryByRole("menuitemradio")).toBeNull()
  expect(api.requests).toHaveLength(0)
})

test("a country can be switched off in the sidebar", async () => {
  save({ place: { country: "DE", region: "BY" } })
  await start()
  await screen.findByRole("button", { name: /^Corpus Christi/ })
  await user.click(screen.getByRole("button", { name: "Holidays: Germany" }))
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Corpus Christi/ })).toBeNull())
})

test("region and more countries are chosen in the settings", async () => {
  await start()
  await user.click(screen.getByRole("button", { name: "Choose countries" }))
  await screen.findByText(/^Guessed from your time zone/)
  await user.click(await screen.findByRole("combobox", { name: "Region" }))
  await user.click(await screen.findByRole("option", { name: "Bayern" }))
  await user.click(await screen.findByRole("button", { name: "Add country" }))
  await user.type(await screen.findByRole("combobox", { name: "Search for a country" }), "Austria")
  await user.click(await screen.findByRole("option", { name: /Austria/ }))
  await waitFor(() => expect(JSON.parse(localStorage.getItem("settings")!)).toMatchObject({ place: { country: "DE", region: "BY" }, moreHolidays: [{ country: "AT", region: "" }] }))
  await user.click(within(screen.getByRole("navigation", { name: "Areas" })).getByRole("button", { name: "Calendar" }))
  await waitFor(() => expect(screen.getAllByRole("button", { name: /^Corpus Christi/ })).toHaveLength(2))
})

test("a chosen time zone moves the clock, an unknown one is ignored", async () => {
  save({ tz: "Asia/Tokyo" })
  await start()
  expect(viewTz()).toBe("Asia/Tokyo")
  expect(now()).toBe("2026-06-03T19:00")
  cleanup()
  save({ tz: "Mars/Base" })
  await start()
  expect(viewTz()).toBe("Europe/Berlin")
})
