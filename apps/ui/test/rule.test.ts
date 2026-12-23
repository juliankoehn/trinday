import { expect, test } from "vitest"
import { createEvent, expand } from "../src/core"
import { describeRule, follow, nthOf, parseRule, presets, writeRule } from "../src/rule"
import { HOME } from "./fake-api"

const WED = "2026-12-23"

test.each([
  ["FREQ=DAILY;INTERVAL=3", "Every 3 days"],
  ["FREQ=WEEKLY", "Weekly on Wednesday"],
  ["FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU;COUNT=5", "Every 2 weeks on Mon, Tue, 5 times"],
  ["FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "Monday to Friday"],
  ["FREQ=MONTHLY;BYDAY=4WE", "Monthly on the fourth Wednesday"],
  ["FREQ=MONTHLY;INTERVAL=2;BYDAY=-1FR", "Every 2 months on the last Friday"],
  ["FREQ=YEARLY;UNTIL=20301231", "Yearly on December 23, until Dec 31, 2030"],
])("%s survives the dialog and reads as: %s", (rule, text) => {
  expect(writeRule(parseRule(rule, WED)!, WED)).toBe(rule)
  expect(describeRule(rule, WED)).toBe(text)
})

test("rules the dialog cannot show are left alone", () => {
  for (const rule of ["FREQ=MONTHLY;BYSETPOS=1;BYDAY=MO,TU", "FREQ=YEARLY;BYMONTH=3", "FREQ=MONTHLY;BYDAY=MO", "FREQ=MONTHLY;BYMONTHDAY=5"]) {
    expect(parseRule(rule, WED)).toBeNull()
    expect(follow(rule, WED, "2026-12-24")).toBe(rule)
  }
})

test("the names of a day in its month", () => {
  expect(nthOf("2026-12-23")).toEqual([{ n: 4, day: "WE" }])
  expect(nthOf("2026-12-25")).toEqual([{ n: 4, day: "FR" }, { n: -1, day: "FR" }])
  expect(nthOf("2026-12-31")).toEqual([{ n: -1, day: "TH" }])
})

test("a new event keeps the sense of its rule on another day", () => {
  expect(follow("FREQ=MONTHLY;BYDAY=4WE", WED, "2026-12-08")).toBe("FREQ=MONTHLY;BYDAY=2TU")
  expect(follow("FREQ=WEEKLY;BYDAY=MO,WE", WED, "2026-12-24")).toBe("FREQ=WEEKLY;BYDAY=MO,TH")
  expect(follow("FREQ=WEEKLY;INTERVAL=2", WED, "2026-12-24")).toBe("FREQ=WEEKLY;INTERVAL=2")
})

test("the core accepts everything the menu offers, and repeats it on the right days", () => {
  const dates = (rule: string, to: string) => {
    const when = { kind: "allDay", start: "2026-12-25", end: "2026-12-26" } as const
    const { upsert } = createEvent({ title: "", location: "", notes: "", reminders: [], color: null, free: false, private: false, guests: [], answer: null, calendarId: HOME, rule, when })
    return expand(upsert, "2026-12-01", to).occurrences.map((o) => o.start)
  }
  for (const rule of presets("2026-12-25")) expect(dates(rule, "2028-01-01").length).toBeGreaterThan(1)
  expect(dates("FREQ=MONTHLY;BYDAY=-1FR", "2027-03-01")).toEqual(["2026-12-25", "2027-01-29", "2027-02-26"])
  expect(dates("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU;COUNT=3", "2027-03-01")).toEqual(["2027-01-04", "2027-01-05", "2027-01-18"])
})

test("the last day is read on the clock of the event", () => {
  // 20:00 on the 30th in New York, already the 31st here.
  const rule = "FREQ=DAILY;UNTIL=20261231T010000Z"
  expect(parseRule(rule, WED, "America/New_York")?.end).toEqual({ kind: "date", day: "2026-12-30" })
  expect(parseRule(rule, WED)?.end).toEqual({ kind: "date", day: "2026-12-31" })
})
