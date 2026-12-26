import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import type { PublicApi } from "../src/book/api"
import { Book } from "../src/book/Book"
import { insideWay, WayProvider } from "../src/book/way"
import { codeOf } from "../src/booking/Embed"
import { w } from "../src/booking/words"
import { inPixels } from "../src/embed/styles"
import { t } from "../src/i18n"
import { FakeApi } from "./fake-api"

const SITE = "https://app.example.com"
const offer = { slug: "talk", title: "Erstgespräch", description: "", minutes: 30, lengths: [], places: [], questions: [], notes: "no", confirm: false, travel: false }
const guests = { page: async () => ({ name: "Ada", offers: [offer] }), free: async () => ({ name: "Ada", offer, slots: [] }) } as unknown as PublicApi
const inside = (page: string) => render(<WayProvider value={insideWay(SITE, page)}><Book api={guests} /></WayProvider>)

beforeEach(() => {
  localStorage.clear()
  history.replaceState(null, "", "/kontakt")
  document.title = "Studio Nord"
})

test("inside a website it leaves the address, the title and the main part alone", async () => {
  const user = userEvent.setup()
  const { container } = inside("ada")
  await user.click(await screen.findByRole("link", { name: /Erstgespräch/ }))
  await screen.findByRole("heading", { level: 2, name: "Erstgespräch" })
  expect([location.pathname, document.title, container.querySelector("main, h1")]).toEqual(["/kontakt", "Studio Nord", null])
  await user.click(screen.getByRole("link", { name: "Ada" }))
  await screen.findByText(w.bookWith("Ada"))
  expect(screen.getByRole("link", { name: /Erstgespräch/ }).getAttribute("href")).toBe(`${SITE}/b/ada/talk`)
  expect(screen.getByRole("link", { name: t.app }).getAttribute("href")).toBe(`${SITE}/`)
})

test("a single booking type does not lead to the others", async () => {
  inside("ada/talk")
  await screen.findByRole("heading", { name: "Erstgespräch" })
  expect(screen.queryByRole("link", { name: "Ada" })).toBeNull()
})

test("going back never leads out of the website", () => {
  const way = insideWay(SITE, "ada/talk")
  const heard = vi.fn()
  const stop = way.subscribe(heard)
  way.go({ address: "/b/ada/talk", start: "2027-01-04T09:00:00Z" })
  way.back()
  way.back()
  expect(way.now()).toEqual({ address: "/b/ada/talk" })
  way.go({ address: "/b#key" }, true)
  way.back()
  expect(way.now()).toEqual({ address: "/b#key" })
  stop()
  way.back()
  expect(heard).toHaveBeenCalledTimes(5)
})

test("sizes do not follow the website, and names of classes stay", () => {
  expect(inPixels(".p-1{padding:.25rem}")).toBe(".p-1{padding:4px}")
  expect(inPixels("@container (width>=36rem){.m{margin:calc(100% + -1.5rem)}}")).toBe("@container (width>=576px){.m{margin:calc(100% + -24px)}}")
  for (const name of [String.raw`.w-\[20rem\]{`, String.raw`.g-\[17\.5rem_minmax\(0\,1fr\)\]{`]) expect(inPixels(name)).toBe(name)
})

test("the code for the website follows what is chosen", async () => {
  const user = userEvent.setup()
  const api = new FakeApi()
  await api.booking("ws", { action: "savePage", page: { handle: "ada", name: "Ada", ignored: [], notify: true, lang: "de" }, tz: "Europe/Berlin", hours: "Arbeitszeit" })
  history.replaceState(null, "", "/bookings/embed")
  render(<App api={api} />)
  const code = (await screen.findByText(/trinday-booking/)).closest("pre")!
  expect(code.textContent).toContain('<trinday-booking page="ada"></trinday-booking>')
  await user.click(screen.getByRole("combobox", { name: w.embed.how }))
  await user.click(await screen.findByRole("option", { name: w.embed.asButton }))
  const text = await screen.findByDisplayValue(w.embed.buttonSample)
  await user.clear(text)
  await user.type(text, 'Zum "Termin"')
  await waitFor(() => expect(code.textContent).toContain('button="Zum &quot;Termin&quot;"'))
  expect(codeOf(SITE, "ada/talk")).toBe(`<script type="module" src="${SITE}/embed.js"></script>\n<trinday-booking page="ada/talk"></trinday-booking>`)
})
