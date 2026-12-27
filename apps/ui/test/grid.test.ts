import { mount } from "@ui-sdk/core/testing"
import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { type Item, convert, snapDays, snapMove, snapRange, snapResize, toItem, toWhen } from "../src/grid/item"
import { layoutDays, layoutMonth, limitRows } from "../src/grid/layout"
import { monthGrid } from "../src/grid/month-grid"
import { timeGrid } from "../src/grid/time-grid"

const item = (over: Partial<Item>): Item => ({ id: "a", title: "A", color: "blue", day: 2, startMin: 600, endMin: 660, end: "", ...over })
const occurrence = { eventId: "e", calendarId: "c", original: null, title: "T", location: "", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, done: null, meeting: null }

test("an occurrence survives the way to the grid and back", () => {
  const night = { ...occurrence, start: "2026-12-23T22:00", end: "2026-12-24T02:00", allDay: false }
  const placed = toItem(night, "blue", "2026-12-21")
  expect(placed).toMatchObject({ day: 2, startMin: 1320, endMin: 1560 })
  expect(toWhen(placed, "2026-12-21", "UTC")).toEqual({ kind: "timed", start: night.start, end: night.end, tz: "UTC" })
  const trip = { ...occurrence, start: "2026-12-19", end: "2026-12-23", allDay: true }
  expect(toItem(trip, "blue", "2026-12-21")).toMatchObject({ day: -2, days: 4 })
  expect(toWhen(toItem(trip, "blue", "2026-12-21"), "2026-12-21", "UTC")).toEqual({ kind: "allDay", start: trip.start, end: trip.end })
})
test("moving snaps to quarter hours and stays inside", () => {
  expect(snapMove(item({}), 7, 1, 22)).toMatchObject({ day: 3, startMin: 615, endMin: 675 })
  expect(snapMove(item({}), 1, 5, 9999)).toMatchObject({ day: 0, startMin: 1425 })
  expect(snapMove(item({ day: 0, startMin: 0, endMin: 3000 }), 7, -9, 0).day).toBe(-2)
  expect(snapResize(item({}), 0, -500).endMin).toBe(615)
  expect(snapRange(605, 596)).toEqual({ startMin: 585, endMin: 615 })
})
test("overlapping events share the width, short ones too", () => {
  const { pieces } = layoutDays([item({}), item({ id: "b", startMin: 630, endMin: 700 }), item({ id: "c", startMin: 700, endMin: 705 }), item({ id: "d", startMin: 715, endMin: 760 })], 7)
  expect(pieces.map((p) => [p.key, p.lane, p.lanes])).toEqual([["a", 0, 2], ["b", 1, 2], ["c", 0, 2], ["d", 1, 2]])
})
test("a month wraps long events at the week and counts what does not fit", () => {
  const weeks = layoutMonth([item({ day: 5, days: 4 }), item({ id: "b", day: 5 }), item({ id: "c", day: 5 })], 2)
  expect(weeks.map((bars) => bars.map((b) => [b.item.id, b.first, b.last, b.row]))).toEqual([[["a", 5, 6, 0], ["b", 5, 5, 1], ["c", 5, 5, 2]], [["a", 0, 1, 0]]])
  const { shown, hidden } = limitRows(weeks[0], 2, 7)
  expect(shown.map((b) => b.item.id)).toEqual(["a"])
  expect(hidden).toEqual([0, 0, 0, 0, 0, 2, 0])
  expect(limitRows(weeks[0], 3, 7).hidden[5]).toBe(0)
})

const point = (type: string, x: number, y: number, on: EventTarget = document) =>
  on.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, isPrimary: true, bubbles: true, cancelable: true, pointerType: "mouse" }))
const key = (name: string, on: EventTarget, init = {}) => on.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init }))

const onRangeSelect = vi.fn()
function setup() {
  const defaultEvents = { a: item({}), t: item({ id: "t", day: 1, days: 3, startMin: 0, endMin: 0 }) }
  const mounted = mount(timeGrid, { defaultEvents, onRangeSelect }, `<root><days><event value="t">T</event><span></span></days><surface><event value="a">A</event><range></range><tail></tail></surface></root>`)
  // 100 px per day, 1 px per minute
  mounted.part("surface")!.getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
  mounted.part("days")!.getBoundingClientRect = () => new DOMRect(0, -30, 700, 30)
  return mounted
}
let view: ReturnType<typeof setup>
beforeEach(() => void (view = setup()))
afterEach(() => {
  view.unmount()
  onRangeSelect.mockClear()
})

async function drag(el: Element, from: [number, number], to: [number, number]) {
  point("pointerdown", ...from, el)
  point("pointermove", (from[0] + to[0]) / 2, (from[1] + to[1]) / 2)
  await view.settle()
  point("pointermove", ...to)
  await view.settle()
}

test("a finished drag moves the event once", async () => {
  await drag(view.part("event", "a")!, [250, 610], [350, 670])
  point("pointerup", 350, 670)
  await view.settle()
  expect(view.state.events.a).toMatchObject({ day: 3, startMin: 660, endMin: 720 })
  expect(view.changes).toHaveLength(1)
})
test.each(["Escape", "pointercancel"])("%s puts the event back", async (how) => {
  const el = view.part("event", "a")!
  await drag(el, [250, 610], [350, 670])
  expect(el.hasAttribute("data-dragging")).toBe(true)
  if (how === "Escape") key("Escape", document)
  else point("pointercancel", 350, 670)
  await view.settle()
  expect(view.changes).toHaveLength(0)
  expect(el.hasAttribute("data-dragging")).toBe(false)
})
test("dragging on empty space selects a range, on an event it does not", async () => {
  await drag(view.part("surface")!, [150, 602], [160, 655])
  point("pointerup", 160, 655)
  await view.settle()
  expect(onRangeSelect).toHaveBeenCalledExactlyOnceWith({ day: 1, startMin: 600, endMin: 660 })
  await drag(view.part("event", "a")!, [250, 610], [350, 670])
  point("pointerup", 350, 670)
  expect(onRangeSelect).toHaveBeenCalledTimes(1)
})
test("dragging across days selects them whole, in either direction, until the pointer comes back", async () => {
  const surface = view.part("surface")!
  await drag(surface, [150, 602], [360, 700])
  expect(parseFloat(view.part("span")!.style.width)).toBeCloseTo(300 / 7, 3)
  point("pointerup", 360, 700)
  await view.settle()
  expect(onRangeSelect).toHaveBeenLastCalledWith({ day: 1, days: 3, startMin: 0, endMin: 0 })
  expect(view.part("span")!.style.width).toBe("")
  await drag(surface, [350, 602], [-40, 602])
  point("pointerup", -40, 602)
  expect(onRangeSelect).toHaveBeenLastCalledWith({ day: 0, days: 4, startMin: 0, endMin: 0 })
  await drag(surface, [150, 602], [360, 700])
  point("pointermove", 170, 655)
  point("pointerup", 170, 655)
  expect(onRangeSelect).toHaveBeenLastCalledWith({ day: 1, startMin: 600, endMin: 660 })
  await drag(surface, [150, 602], [360, 700])
  key("Escape", document)
  expect(onRangeSelect).toHaveBeenCalledTimes(3)
  // Drawing a time down along the edge of a day does not slip into the next.
  expect([snapDays(1.9, 2.1, 7).days, snapDays(1.1, 0.9, 7).days, snapDays(1.9, 2.3, 7).days]).toEqual([1, 1, 2])
})
test("above the hours a drag selects whole days", async () => {
  await drag(view.part("days")!, [250, -10], [460, -10])
  point("pointerup", 460, -10)
  expect(onRangeSelect).toHaveBeenCalledExactlyOnceWith({ day: 2, days: 3, startMin: 0, endMin: 0 })
})
test("a month selects days across weeks", async () => {
  const onRangeSelect = vi.fn()
  const month = mount(monthGrid, { weeks: 5, columns: 5, onRangeSelect }, `<root><cell value="3"></cell><cell value="4"></cell><span value="0"></span><span value="1"></span><span value="2"></span></root>`)
  month.part("root")!.getBoundingClientRect = () => new DOMRect(0, 0, 500, 500)
  await drag(month.part("cell", "3")!, [350, 50], [150, 150])
  await month.settle()
  expect(["0", "1", "2"].map((week) => [month.part("span", week)!.style.left, month.part("span", week)!.style.width])).toEqual([["60%", "40%"], ["0%", "40%"], ["", ""]])
  point("pointerup", 150, 150)
  expect(onRangeSelect).toHaveBeenCalledExactlyOnceWith(3, 6)
  month.unmount()
})
test("the keyboard moves and resizes", async () => {
  key("ArrowDown", view.part("event", "a")!, { altKey: true })
  key("ArrowRight", view.part("event", "t")!, { altKey: true, shiftKey: true })
  await view.settle()
  expect(view.state.events.a).toMatchObject({ startMin: 615, endMin: 675 })
  expect(view.state.events.t.days).toBe(4)
})
test("a month moves events by days and weeks", async () => {
  const onMove = vi.fn()
  const month = mount(monthGrid, { weeks: 5, onMove }, `<root><event value="a#0">A</event></root>`)
  month.part("root")!.getBoundingClientRect = () => new DOMRect(0, 0, 700, 500)
  const el = month.part("event", "a#0")!
  await drag(el, [50, 50], [160, 155])
  point("pointerup", 160, 155)
  key("ArrowUp", el, { altKey: true })
  await month.settle()
  expect(onMove.mock.calls).toEqual([["a", 8, false], ["a", -7, false]])
  month.unmount()
})
test("an event that began the evening before keeps its day", () => {
  expect(snapMove(item({ day: -1, startMin: 1320, endMin: 1560 }), 7, 0, 15)).toMatchObject({ day: -1, startMin: 1335 })
})
test("changing the day keeps an odd time", () => {
  expect(snapMove(item({ startMin: 550, endMin: 580 }), 7, 1, 0)).toMatchObject({ day: 3, startMin: 550, endMin: 580 })
})
test("an all-day event dropped in the grid starts there and lasts an hour", () => {
  expect(convert(item({ days: 2, startMin: 0, endMin: 0 }), 7, 1, "grid", { day: 4, minute: 637 })).toMatchObject({ day: 4, days: undefined, startMin: 600, endMin: 660 })
  expect(convert(item({ days: 1 }), 7, 1, "bars", { day: 4, minute: 0 })).toBeUndefined()
})
test("a timed event dropped above the grid covers its days", () => {
  expect(convert(item({ day: 2, startMin: 540, endMin: 600 }), 7, 1, "bars", { day: 3, minute: -9 })).toMatchObject({ day: 3, days: 1 })
  expect(convert(item({ day: 2, startMin: 1320, endMin: 1560 }), 7, 0, "bars", { day: 2, minute: -9 })).toMatchObject({ day: 2, days: 2 })
})

test("a month without weekends drops what lies on them and cuts what reaches into them", () => {
  const bar = (id: string, day: number, days: number) => ({ id, title: id, color: "blue", day, days, startMin: 0, endMin: 0, end: "" })
  const [week] = layoutMonth([bar("weekend", 5, 2), bar("friday", 4, 3), bar("on", 4, 5)], 1, 5)
  expect(week.map(({ item, first, last, after }) => [item.id, first, last, after])).toEqual([["friday", 4, 4, false], ["on", 4, 4, true]])
})

test("a task dragged from the all-day row into the hours keeps its length", () => {
  const bar = { id: "a", title: "", color: "gray", day: 0, days: 1, startMin: 0, endMin: 0, end: "", minutes: 120 }
  expect(convert(bar, 7, 0, "grid", { day: 2, minute: 630 })).toMatchObject({ day: 2, days: undefined, startMin: 600, endMin: 720 })
})
