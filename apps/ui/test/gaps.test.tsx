import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, test } from "vitest"
import { App } from "../src/App"
import { addDays, dayOf, now } from "../src/dates"
import { cellAt, isCopy } from "../src/grid/press"
import { A, event, FakeApi } from "./fake-api"

const today = dayOf(now())
const tz = "Europe/Berlin"
const at = (day: string, start: string, end: string) => ({ kind: "timed" as const, start: `${day}T${start}`, end: `${day}T${end}`, tz })
const user = userEvent.setup()
let api: FakeApi

beforeEach(() => {
  localStorage.clear()
  api = new FakeApi()
})
const start = async () => {
  render(<App api={api} retryMs={20} />)
  await screen.findByRole("button", { name: "Persönlich" })
}
const card = (title: string) => screen.findByRole("button", { name: new RegExp(`^${title}`) })
const choose = async (label: string, option: string) => {
  await user.click(screen.getByRole("combobox", { name: label }))
  await user.click(await screen.findByRole("option", { name: option }))
}
const pick = async (el: Element, item: string) => {
  fireEvent.contextMenu(el, { clientX: 5, clientY: 5 })
  await user.click(await screen.findByRole("menuitem", { name: new RegExp(`^${item}`) }))
}
const all = () => [...api.events.values()]

describe("marks", () => {
  test("the editor sets colour, free and private, and the grid says so", async () => {
    api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), version: 1 }))
    await start()
    await user.click(await card("Focus"))
    await user.click(await screen.findByRole("radio", { name: "Red" }))
    await choose("Show as", "Free")
    await choose("Visibility", "Private")
    await user.click(screen.getByRole("button", { name: "Save" }))
    await waitFor(() => expect(api.events.get(A)).toMatchObject({ color: "red", free: true, private: true }))
    const el = await card("Focus")
    expect(el.dataset.color).toBe("red")
    expect(el.getAttribute("aria-label")).toMatch(/Free, Private/)
  })

  test("the right click menu changes, copies and deletes", async () => {
    api.events.set(A, event(A, { title: "Focus", when: at(today, "09:00", "10:00"), rule: null, version: 1 }))
    await start()
    await pick(await card("Focus"), "Show as free")
    await waitFor(() => expect(api.events.get(A)?.free).toBe(true))
    await pick(await card("Focus"), "Duplicate")
    await waitFor(() => expect(all().map((e) => e.title)).toEqual(["Focus", "Focus"]))
    await pick(screen.getAllByRole("button", { name: /^Focus/ })[0], "Delete")
    await waitFor(() => expect(all()).toHaveLength(1))
  })

  test("copying a date of a series and pasting makes a single event", async () => {
    api.events.set(A, event(A, { title: "Standup", when: at(today, "09:00", "10:00"), rule: "FREQ=DAILY;COUNT=1", version: 1 }))
    await start()
    act(() => screen.getByRole("button", { name: /^Standup/ }).focus())
    await user.keyboard("{Control>}c{/Control}{Control>}v{/Control}")
    await waitFor(() => expect(all().map((e) => e.rule)).toEqual(["FREQ=DAILY;COUNT=1", null]))
    expect(all()[1]).toMatchObject({ title: "Standup", when: { start: `${today}T09:00`, end: `${today}T10:00` } })
  })

  test("a place on screen names its day and minute", () => {
    document.body.innerHTML = '<div data-cells="7" data-hours=""></div>'
    document.body.firstElementChild!.getBoundingClientRect = () => new DOMRect(100, 0, 700, 1440)
    expect(cellAt(350, 600)).toEqual({ day: 2, minute: 600 })
    expect(cellAt(50, 600)).toBeUndefined()
    document.body.innerHTML = ""
  })

  test("only a drag that ends with Ctrl copies", () => {
    expect(isCopy(new MouseEvent("pointerup", { ctrlKey: true }))).toBe(true)
    expect(isCopy(new MouseEvent("pointerup"))).toBe(false)
    expect(isCopy(new KeyboardEvent("keydown", { ctrlKey: true }))).toBe(false)
  })
})
void addDays
void within
