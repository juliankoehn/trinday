export type Ev = {
  id: string
  day: number
  startMin: number
  endMin: number
  hue: "work" | "priv" | "fam" | "ms"
  title: string
}

export const STEP = 15
const DAY = 1440
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const snap = (min: number) => Math.round(min / STEP) * STEP

export function snapMove(ev: Ev, dDays: number, dMin: number): Ev {
  const length = ev.endMin - ev.startMin
  const startMin = clamp(snap(ev.startMin + dMin), 0, DAY - length)
  return { ...ev, day: clamp(ev.day + dDays, 0, 6), startMin, endMin: startMin + length }
}

export function snapResize(ev: Ev, dMin: number): Ev {
  return { ...ev, endMin: clamp(snap(ev.endMin + dMin), ev.startMin + STEP, DAY) }
}
