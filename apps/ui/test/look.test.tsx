import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { brandOf, type PublicApi } from "../src/book/api"
import { Book } from "../src/book/Book"
import { contrastToWhite, inkOn } from "../src/book/Card"
import * as picture from "../src/booking/picture"
import { w } from "../src/booking/words"
import { FakeApi } from "./fake-api"

const user = userEvent.setup()
let api: FakeApi
beforeEach(() => {
  localStorage.clear()
  vi.restoreAllMocks()
  api = new FakeApi()
  void api.booking("ws", { action: "savePage", page: { handle: "ada", name: "Ada", ignored: [], notify: true, lang: "de" }, tz: "Europe/Berlin", hours: "Arbeitszeit" })
})
const open = async () => {
  history.replaceState(null, "", "/bookings/look")
  render(<App api={api} />)
  await screen.findByText(w.look.colorText)
}

test("text can be read on every colour", () => {
  expect(contrastToWhite("#ffffff")).toBeCloseTo(1)
  expect(contrastToWhite("#000000")).toBeCloseTo(21)
  for (const color of ["#1c4480", "#ffee00", "#777777", "#ff0000", "#808080", "#00ff00"]) {
    const white = contrastToWhite(color)
    expect(inkOn(color) === "#ffffff" ? white : 21 / white).toBeGreaterThanOrEqual(4.5)
  }
})

test("a colour is saved at once, also when the page is left right away", async () => {
  await open()
  await user.click(screen.getByRole("button", { name: `${w.look.color} #1c4480` }))
  await waitFor(() => expect(api.looks).toEqual([[undefined, { action: "style", color: "#1c4480", plain: false }]]))
  await user.click(screen.getByRole("switch", { name: w.look.plain }))
  await user.click(screen.getByRole("button", { name: w.tabs.page }))
  await waitFor(() => expect(api.looks[1]).toEqual([undefined, { action: "style", color: "#1c4480", plain: true }]))
})

test("a logo is made small, shown and taken away", async () => {
  vi.spyOn(picture, "shrink").mockResolvedValueOnce("AAAA").mockRejectedValueOnce(new Error())
  await open()
  const file = new File(["x"], "logo.png", { type: "image/png" })
  await user.upload(screen.getByLabelText(w.look.logo), file)
  await user.click(await screen.findByRole("button", { name: w.look.removes.logo }))
  await waitFor(() => expect(api.looks.map(([, command]) => command)).toEqual([{ action: "picture", picture: "logo", image: "AAAA" }, { action: "picture", picture: "logo", image: null }]))
  await user.upload(screen.getByLabelText(w.look.logo), file)
  await screen.findByText(w.look.unreadable)
})

test("without Pro it leads to the plans and changes nothing", async () => {
  api.look.included = false
  await open()
  screen.getByText(w.look.proTitle)
  expect(screen.getByRole<HTMLButtonElement>("button", { name: `${w.look.color} #1c4480` }).matches(":disabled")).toBe(true)
  await user.click(screen.getByRole("button", { name: w.look.toPlan }))
  await waitFor(() => expect(location.pathname).toMatch(/plan/))
})

test("guests see the look, and the note only without it", async () => {
  const brand = { color: "#1c4480", plain: true, logo: "ab12", cover: null }
  expect(brandOf("ada", brand)?.logo).toBe("/api/looks/ada/logo?ab12")
  history.replaceState(null, "", "/b/ada")
  const guests = { page: async () => ({ name: "Ada", brand, offers: [] }) } as unknown as PublicApi
  const { container, unmount } = render(<Book api={guests} />)
  await screen.findByText(w.bookWith("Ada"))
  expect(container.querySelector("img")?.getAttribute("src")).toBe("/api/looks/ada/logo?ab12")
  expect(container.querySelector("main")?.style.getPropertyValue("--color-brand")).toBe("#1c4480")
  expect(screen.queryByRole("link", { name: "Trinday" })).toBeNull()
  unmount()
  render(<Book api={{ page: async () => ({ name: "Ada", offers: [] }) } as unknown as PublicApi} />)
  await screen.findByRole("link", { name: "Trinday" })
})

test("without the plan the look can still be taken away, piece by piece", async () => {
  api.look = { color: "#1c4480", plain: true, logo: null, cover: null, included: false }
  await open()
  expect(screen.getByRole("button", { name: `${w.look.color} #2563c9` }).matches(":disabled")).toBe(true)
  await user.click(screen.getByRole("button", { name: w.look.usual }))
  await waitFor(() => expect(api.looks).toEqual([[undefined, { action: "style", color: null, plain: true }]]))
  await user.click(screen.getByRole("switch", { name: w.look.plain }))
  await waitFor(() => expect(api.looks[1]).toEqual([undefined, { action: "style", color: null, plain: false }]))
})
