export type Ev = {
  id: string
  /** Column of the start, 0 is Monday. Negative when it began before this week. */
  day: number
  /** Set for all-day events: how many days it covers. The minutes are ignored then. */
  days?: number
  startMin: number
  /** Minutes from midnight of the start day, so above 1440 for an event that ends the next day. */
  endMin: number
  hue: "work" | "priv" | "fam" | "ms"
  title: string
}

export const STEP = 15
export const DAY = 1440
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const snap = (min: number) => Math.round(min / STEP) * STEP

export function snapMove(ev: Ev, dDays: number, dMin: number): Ev {
  if (ev.days) return { ...ev, day: clamp(ev.day + dDays, 1 - ev.days, 6) }
  const startMin = clamp(snap(ev.startMin + dMin), 0, DAY - STEP)
  return { ...ev, day: clamp(ev.day + dDays, 0, 6), startMin, endMin: startMin + ev.endMin - ev.startMin }
}

export function snapResize(ev: Ev, dDays: number, dMin: number): Ev {
  if (ev.days) return { ...ev, days: Math.max(1, ev.days + dDays, 1 - ev.day) }
  return { ...ev, endMin: clamp(snap(ev.endMin + dMin), ev.startMin + STEP, ev.startMin + DAY - STEP) }
}
