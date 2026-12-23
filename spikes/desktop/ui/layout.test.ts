import { expect, test } from "vitest"
import { layoutWeek } from "./layout"
import type { Ev } from "./snap"

const timed = (id: string, day: number, startMin: number, endMin: number): Ev => ({ id, day, startMin, endMin, hue: "work", title: id })
const allDay = (id: string, day: number, days: number): Ev => ({ ...timed(id, day, 0, 0), days })
const week = (...events: Ev[]) => layoutWeek(Object.fromEntries(events.map((ev) => [ev.id, ev])))

test("an event past midnight becomes one piece per day", () => {
  const { pieces } = week(timed("a", 2, 1320, 1560))
  expect(pieces.map(({ key, day, from, to }) => ({ key, day, from, to }))).toEqual([
    { key: "a", day: 2, from: 1320, to: 1440 },
    { key: "a#1", day: 3, from: 0, to: 120 },
  ])
})
test("an event ending at midnight stays one piece", () => expect(week(timed("a", 2, 1320, 1440)).pieces).toHaveLength(1))
test("Sunday night shows only the part in this week", () => expect(week(timed("a", 6, 1320, 1560)).pieces).toHaveLength(1))
test("Sunday night of last week shows its morning", () => {
  expect(week(timed("a", -1, 1320, 1560)).pieces).toMatchObject([{ key: "a#1", day: 0, from: 0, to: 120 }])
})
test("the morning piece shares its column with overlapping events", () => {
  const { pieces } = week(timed("a", 2, 1320, 1560), timed("b", 3, 60, 120))
  expect(pieces.filter((p) => p.day === 3).map((p) => p.lanes)).toEqual([2, 2])
})
test("a timed event of a day or longer goes to the bar", () => {
  const { pieces, bars } = week(timed("a", 1, 1080, 1080 + 2 * 1440))
  expect(pieces).toHaveLength(0)
  expect(bars).toMatchObject([{ first: 1, last: 3 }])
})
test("bars are cut at the week and say so", () => {
  expect(week(allDay("a", -2, 12)).bars).toMatchObject([{ first: 0, last: 6, before: true, after: true }])
  expect(week(allDay("a", 5, 2)).bars).toMatchObject([{ first: 5, last: 6, before: false, after: false }])
})
test("overlapping bars stack, the rest share a row", () => {
  const { bars, rows } = week(allDay("a", 0, 3), allDay("b", 2, 2), allDay("c", 4, 1))
  expect(Object.fromEntries(bars.map((b) => [b.ev.id, b.row]))).toEqual({ a: 0, b: 1, c: 0 })
  expect(rows).toBe(2)
})
test("events outside the week are left out", () => {
  const { pieces, bars } = week(allDay("a", 7, 1), allDay("b", -3, 3), timed("c", 8, 60, 120))
  expect([...pieces, ...bars]).toHaveLength(0)
})
