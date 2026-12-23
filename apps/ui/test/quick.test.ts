import { describe, expect, test } from "vitest"
import { hasTime, parseQuick, whenOfQuick } from "../src/quick"

// A Wednesday.
const now = "2026-12-23T10:00"
const read = (text: string) => {
  const quick = parseQuick(text, now)
  const { start, end } = whenOfQuick(quick, now, "Europe/Berlin")
  return [quick.title, start, end, ...(quick.rule ? [quick.rule] : [])]
}

describe("one line becomes an event", () => {
  test.each([
    ["Zahnarzt morgen 15 Uhr", "Zahnarzt", "2026-12-24T15:00", "2026-12-24T16:00"],
    ["Morgen um 9:30 Frühstück mit Ana", "Frühstück mit Ana", "2026-12-24T09:30", "2026-12-24T10:30"],
    ["Essen Freitag 12-13 Uhr", "Essen", "2026-12-25T12:00", "2026-12-25T13:00"],
    ["Workshop am 7.1. von 9 bis 17 Uhr", "Workshop", "2027-01-07T09:00", "2027-01-07T17:00"],
    ["Urlaub 24.12. bis 2.1.", "Urlaub", "2026-12-24", "2027-01-03"],
    ["Messe 12.-14.3.", "Messe", "2027-03-12", "2027-03-15"],
    ["Geburtstag Oma 5. Mai", "Geburtstag Oma", "2027-05-05", "2027-05-06"],
    ["Sport heute 18:00 für 90 Minuten", "Sport", "2026-12-23T18:00", "2026-12-23T19:30"],
    ["Anruf in 2 Wochen 8.15 Uhr", "Anruf", "2027-01-06T08:15", "2027-01-06T09:15"],
    ["Lunch with Ana Friday 1-2pm", "Lunch with Ana", "2026-12-25T13:00", "2026-12-25T14:00"],
    ["Call at 3 tomorrow for 30 min", "Call", "2026-12-24T15:00", "2026-12-24T15:30"],
    ["Brunch Sunday 11-1pm", "Brunch", "2026-12-27T11:00", "2026-12-27T13:00"],
    ["Flight December 28th 6:45 am", "Flight", "2026-12-28T06:45", "2026-12-28T07:45"],
    ["Party 31.12. 22 bis 2 Uhr", "Party", "2026-12-31T22:00", "2027-01-01T02:00"],
    ["Review 2027-02-01", "Review", "2027-02-01", "2027-02-02"],
    ["Essen mit Jan 19 Uhr", "Essen mit Jan", "2026-12-23T19:00", "2026-12-23T20:00"],
    ["Essen mit Jan 19:30", "Essen mit Jan", "2026-12-23T19:30", "2026-12-23T20:30"],
    ["Dinner Jan 19 7pm", "Dinner", "2027-01-19T19:00", "2027-01-19T20:00"],
    ["Daily 11:30", "Daily", "2026-12-23T11:30", "2026-12-23T12:30"],
    ["Yoga 9 Uhr", "Yoga", "2026-12-24T09:00", "2026-12-24T10:00"],
  ])("%s", (text, ...expected) => expect(read(text)).toEqual(expected))

  test("repeats", () => {
    expect(read("Standup jeden Montag 9 Uhr")).toEqual(["Standup", "2026-12-28T09:00", "2026-12-28T10:00", "FREQ=WEEKLY;BYDAY=MO"])
    expect(read("Gym every other Wednesday 7am")).toEqual(["Gym", "2026-12-23T07:00", "2026-12-23T08:00", "FREQ=WEEKLY;INTERVAL=2;BYDAY=WE"])
    expect(read("Müll alle 2 Wochen 20 Uhr")).toEqual(["Müll", "2026-12-23T20:00", "2026-12-23T21:00", "FREQ=WEEKLY;INTERVAL=2"])
  })

  test("every morning is every day", () => expect(read("Jeden Morgen Yoga 7 Uhr")).toEqual(["Yoga", "2026-12-24T07:00", "2026-12-24T08:00", "FREQ=DAILY"]))

  test("a date behind the place counts, and a link stays beside it", () => {
    expect(parseQuick("Lunch @ Cafe Blau morgen 12 Uhr", now)).toMatchObject({ title: "Lunch", location: "Cafe Blau", day: "2026-12-24", start: 720 })
    expect(parseQuick("Sync 14 Uhr https://meet.google.com/abc-defg-hij @ Raum 3", now)).toMatchObject({ title: "Sync", location: "Raum 3 https://meet.google.com/abc-defg-hij" })
  })

  test("place, link and calendar", () => {
    expect(parseQuick("Klettern Samstag 10 Uhr #sport @ Boulderwelt West", now, ["Arbeit", "Sport"])).toMatchObject({ title: "Klettern", location: "Boulderwelt West", calendar: "Sport", day: "2026-12-26" })
    expect(parseQuick("Sync 14 Uhr https://meet.google.com/abc-defg-hij", now)).toMatchObject({ title: "Sync", location: "https://meet.google.com/abc-defg-hij" })
  })

  test("words and numbers that are no date stay in the title", () => {
    for (const text of ["Kapitel 3 lesen", "so geht es", "Do the laundry", "Version 2.0 planen", "Raum 12-13", "Marsch für das Leben", "31.2. gibt es nicht", "Issue #42 fixen", "Weekly"]) {
      const quick = parseQuick(text, now)
      expect([quick.title, hasTime(quick)]).toEqual([text, false])
    }
  })
})
