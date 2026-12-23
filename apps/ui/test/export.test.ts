import { expect, test } from "vitest"
import type { Calendar } from "../src/api"
import { exportFiles } from "../src/export"
import { A, event, HOME } from "./fake-api"

const calendar = (id: string, name: string): Calendar => ({ id, name, color: "blue", visible: true, version: 1 })

test("names of files are harmless and differ", () => {
  const names = ["../Büro: A/B", "...", "", "x".repeat(100), "x".repeat(99), "\u0000a"]
  const calendars = new Map(names.map((name, i) => [String(i), calendar(String(i), name)]))
  const { files } = exportFiles({ calendars, events: new Map() }, undefined, new Date(0))
  expect(files.map((file) => file.name)).toEqual(["-Büro- A-B.ics", "calendar.ics", "calendar (2).ics", `${"x".repeat(60)}.ics`, `${"x".repeat(60)} (2).ics`, "-a.ics", "calendar.json"])
})

test("an event that iCalendar cannot hold is counted and stays in the other file", () => {
  const broken = event(A, { calendarId: HOME, when: { kind: "timed", start: "2026-12-23T09:00", end: "2026-12-23T10:00", tz: "Nowhere/City" } })
  const { files, failed } = exportFiles({ calendars: new Map([[HOME, calendar(HOME, "a")]]), events: new Map([[A, broken]]) }, undefined, new Date(0))
  expect(failed).toBe(1)
  expect(JSON.parse(files[1].text).events).toHaveLength(1)
})
