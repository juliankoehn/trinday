import { expect, test } from "vitest"
import { type Ev, snapMove, snapResize } from "./snap"

const ev: Ev = { id: "a", day: 2, startMin: 600, endMin: 660, hue: "work", title: "A" }
const trip: Ev = { id: "t", day: 1, days: 3, startMin: 0, endMin: 0, hue: "fam", title: "T" }

test("snaps to 15 minutes", () => expect(snapMove(ev, 1, 22)).toMatchObject({ day: 3, startMin: 615, endMin: 675 }))
test("runs past midnight and keeps its length", () => expect(snapMove(ev, 0, 800)).toMatchObject({ startMin: 1395, endMin: 1455 }))
test("always starts on the day it is dropped on", () => expect(snapMove(ev, 0, 2000)).toMatchObject({ startMin: 1425, endMin: 1485 }))
test("stays inside the week", () => expect(snapMove(ev, -9, 0).day).toBe(0))
test("never shorter than 15 minutes", () => expect(snapResize(ev, 0, -500).endMin).toBe(615))
test("a timed event stays shorter than a day", () => expect(snapResize(ev, 0, 5000).endMin).toBe(2025))
test("an all-day event moves by days only", () => expect(snapMove(trip, 2, 300)).toEqual({ ...trip, day: 3 }))
test("one day of an all-day event stays visible", () => {
  expect(snapMove(trip, -9, 0).day).toBe(-2)
  expect(snapMove(trip, 9, 0).day).toBe(6)
})
test("an all-day event resizes by days, down to one", () => {
  expect(snapResize(trip, 2, 0).days).toBe(5)
  expect(snapResize(trip, -9, 0).days).toBe(1)
})
