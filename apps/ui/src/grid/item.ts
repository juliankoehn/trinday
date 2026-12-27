import type { Answer, Occurrence, When } from "../core"
import { addDays, dayOf, daysBetween, minutesOf, timeAt } from "../dates"

export const DAY = 1440
export const STEP = 15

/** An occurrence placed relative to the first day on screen. */
export type Item = {
  id: string
  title: string
  color: string
  /** Column of the start. Negative when it began before the first day. */
  day: number
  /** Set for all-day events: how many days it covers. The minutes are ignored then. */
  days?: number
  startMin: number
  /** Minutes from midnight of the start day, so above 1440 for an event that ends the next day. */
  endMin: number
  end: string
  free?: boolean
  private?: boolean
  /** The user's answer to an invitation. */
  answer?: Answer
  /** Can only be looked at or copied. */
  fixed?: boolean
  /** Set for a task. */
  done?: boolean
  /** How long a task takes, for when it moves among the hours. */
  minutes?: number
  /** Set while the server does not have it yet. */
  state?: "waiting" | "issue"
}
export type Items = Record<string, Item>

export const keyOf = (o: Pick<Occurrence, "eventId" | "original">) => `${o.eventId}|${o.original ?? ""}`

export function toItem(o: Occurrence, color: string, from: string): Item {
  const day = daysBetween(from, dayOf(o.start))
  const base = { id: keyOf(o), title: o.title, color: o.color ?? color, day, end: o.end, free: o.free, private: o.private, done: o.done ?? undefined, answer: o.answer ?? undefined }
  if (o.allDay) return { ...base, days: daysBetween(o.start, o.end), startMin: 0, endMin: 0 }
  const startMin = minutesOf(o.start)
  return { ...base, startMin, endMin: daysBetween(dayOf(o.start), dayOf(o.end)) * DAY + minutesOf(o.end) }
}

export function toWhen(item: Pick<Item, "day" | "days" | "startMin" | "endMin">, from: string, tz: string): When {
  const start = addDays(from, item.day)
  if (item.days) return { kind: "allDay", start, end: addDays(start, item.days) }
  return { kind: "timed", start: timeAt(start, item.startMin), end: timeAt(start, item.endMin), tz }
}

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const snap = (minutes: number) => Math.round(minutes / STEP) * STEP

/** Events from 24 hours on lie above the grid like all-day events. */
export const isBar = (item: Item) => item.days !== undefined || item.endMin - item.startMin >= DAY
export const barDays = (item: Item) => item.days ?? Math.ceil(item.endMin / DAY)

export function snapMove(item: Item, columns: number, dDays: number, dMin: number): Item {
  if (isBar(item)) return { ...item, day: clamp(item.day + dDays, 1 - barDays(item), columns - 1) }
  const startMin = dMin ? clamp(snap(item.startMin + dMin), 0, DAY - STEP) : item.startMin
  // An event from the evening before starts left of the first day.
  return { ...item, day: clamp(item.day + dDays, Math.min(0, item.day), columns - 1), startMin, endMin: startMin + item.endMin - item.startMin }
}

export function snapResize(item: Item, dDays: number, dMin: number): Item {
  if (item.days) return { ...item, days: Math.max(1, item.days + dDays, 1 - item.day) }
  if (isBar(item) || !dMin) return item
  return { ...item, endMin: clamp(snap(item.endMin + dMin), item.startMin + STEP, item.startMin + DAY - STEP) }
}

export function snapRange(from: number, to: number) {
  const first = clamp(Math.floor(Math.min(from, to) / STEP) * STEP, 0, DAY - STEP)
  return { startMin: first, endMin: clamp(Math.ceil(Math.max(from, to) / STEP) * STEP, first + STEP, DAY) }
}

/** The days between two places across, counted in columns. The next day only counts once the pointer is clearly in it. */
export function snapDays(from: number, to: number, columns: number) {
  const day = clamp(Math.floor(from), 0, columns - 1)
  const other = clamp(Math.floor(to > from ? to - 0.2 : to + 0.2), 0, columns - 1)
  return { day: Math.min(day, other), days: Math.abs(other - day) + 1 }
}

/** Turns an event into the kind of the area it is dragged over: all-day above the grid, timed inside. */
export function convert(item: Item, columns: number, dDays: number, over: "bars" | "grid", at: { day: number; minute: number }): Item | undefined {
  if (item.days && over === "grid") {
    const length = Math.min(item.minutes ?? 60, DAY - STEP)
    const startMin = clamp(snap(at.minute - 30), 0, DAY - length)
    return { ...item, days: undefined, day: clamp(at.day, 0, columns - 1), startMin, endMin: startMin + length }
  }
  if (!isBar(item) && over === "bars") {
    return { ...item, days: Math.ceil(item.endMin / DAY) || 1, day: clamp(item.day + dDays, Math.min(0, item.day), columns - 1), startMin: 0, endMin: 0 }
  }
}
