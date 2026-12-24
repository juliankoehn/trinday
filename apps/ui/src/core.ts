import type { Call } from "./calls"
import init, * as wasm from "./core-pkg/domain.js"
import wasmUrl from "./core-pkg/domain_bg.wasm?url"
import { viewTz } from "./dates"

/** `end` is exclusive. */
export type When =
  | { kind: "timed"; start: string; end: string; tz: string }
  | { kind: "allDay"; start: string; end: string }
export type Answer = "open" | "accepted" | "tentative" | "declined"
/** Neither the organizer nor the user. `email` is in lower case. */
export type Guest = { email: string; name: string; optional: boolean; answer: Answer }
export type Details = {
  title: string
  location: string
  notes: string
  reminders: number[]
  /** `null` takes the colour of the calendar. */
  color: string | null
  free: boolean
  private: boolean
  guests: Guest[]
  /** What the user answered. Only set for an invitation. */
  answer: Answer | null
  when: When
}
/** `minutes` is how long it will take. Without `planned` it has no place on the calendar and its `when` means nothing. */
export type Task = { done: boolean; planned: boolean; due: string | null; minutes: number }
export type Edit = Details & {
  rule: string | null
  calendarId: string
  task?: Task | null
  /** The provider of the calendar still has to make the call. Its link becomes the location. */
  call?: Call | null
  /** The user chose the zone of `when`; otherwise the event keeps its own. */
  ownZone?: boolean
}
export type CalendarEvent = Omit<Edit, "ownZone"> & {
  id: string
  exceptions: { original: string; details: Details | null }[]
  /** Why it cannot be changed. An `invitation` can be answered. Only the server sets this. */
  locked?: "invitation" | "guests" | "format" | "copy" | "foreign" | null
  /** Who invited the user. Only the server sets this. */
  organizer?: { email: string; name: string } | null
  version: number
}
/** `url` leads into a video call. */
export type Service = "meet" | "teams" | "zoom" | "jitsi"
export type Meeting = { service: Service; url: string }
export type Occurrence = Omit<Details, "when"> & {
  eventId: string
  calendarId: string
  original: string | null
  start: string
  end: string
  allDay: boolean
  /** Set for a task. */
  done: boolean | null
  meeting: Meeting | null
}
/** `at` is the moment to remind, as ISO time in UTC. */
export type Reminder = Occurrence & { at: string; startsAt: string; endsAt: string }
export type Scope = "this" | "following" | "all"
export type EventChanges = { upsert: CalendarEvent[]; delete: string[] }

export { viewTz }

export const loadCore = () => init({ module_or_path: wasmUrl })

export function expand(events: CalendarEvent[], from: string, to: string, tz = viewTz()) {
  return JSON.parse(wasm.expand(JSON.stringify(events), from, to, tz)) as { occurrences: Occurrence[]; failed: string[] }
}
export const remindersOf = (events: CalendarEvent[], from: number, to: number): Reminder[] => JSON.parse(wasm.reminders(JSON.stringify(events), from, to, viewTz()))
export const meetingOf = (location: string, notes: string): Meeting | null => JSON.parse(wasm.meeting(location, notes))

/** A calendar as an iCalendar file, and the ids of events it could not include. */
export const icalOf = (name: string, events: CalendarEvent[], now: number): { text: string; failed: string[] } => JSON.parse(wasm.ical(name, JSON.stringify(events), now))

/** The same moment on the clock of another zone. */
export const convertTime = (time: string, from: string, to: string): string => wasm.convert(time, from, to)

export const createEvent = (edit: Edit): EventChanges => JSON.parse(wasm.create(JSON.stringify(edit), crypto.randomUUID()))

export const changeEvent = (event: CalendarEvent, original: string | null, scope: Scope, edit: Edit): EventChanges =>
  JSON.parse(wasm.change(JSON.stringify(event), original, scope, JSON.stringify(edit), crypto.randomUUID()))

export const removeEvent = (event: CalendarEvent, original: string | null, scope: Scope): EventChanges =>
  JSON.parse(wasm.remove(JSON.stringify(event), original, scope))

/** Without `original` for the whole series. */
export const respondEvent = (event: CalendarEvent, original: string | null, answer: Answer): CalendarEvent => JSON.parse(wasm.respond(JSON.stringify(event), original, answer))

type Side = CalendarEvent | null
/** `event` is null when it is gone. In a conflict it holds the user's version of the fields both sides changed. */
export const mergeEvent = (base: Side, mine: Side, theirs: Side): { event: Side; conflict: boolean } =>
  JSON.parse(wasm.merge(JSON.stringify(base), JSON.stringify(mine), JSON.stringify(theirs)))
