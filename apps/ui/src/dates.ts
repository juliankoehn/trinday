/** Days are ISO strings like "2026-12-23", times "2026-12-23T09:30". Both are local and compare as text. */

const MS = 86_400_000
const pad = (value: number) => String(value).padStart(2, "0")

export const addDays = (day: string, days: number) => new Date(Date.parse(`${day}T00:00Z`) + days * MS).toISOString().slice(0, 10)
export const daysBetween = (from: string, to: string) => Math.round((Date.parse(`${to}T00:00Z`) - Date.parse(`${from}T00:00Z`)) / MS)
export const dayOf = (time: string) => time.slice(0, 10)
export const minutesOf = (time: string) => Number(time.slice(11, 13)) * 60 + Number(time.slice(14, 16))
export const clock = (minutes: number) => `${pad(Math.floor(minutes / 60) % 24)}:${pad(minutes % 60)}`

/** Minutes may run past midnight. */
export const timeAt = (day: string, minutes: number) => `${addDays(day, Math.floor(minutes / 1440))}T${clock(((minutes % 1440) + 1440) % 1440)}`

let chosenTz: string | null = null
/** `null` follows the system. */
export const setViewTz = (tz: string | null) => void (chosenTz = tz)
/** The zone everything on screen is in. */
export const viewTz = () => chosenTz ?? Intl.DateTimeFormat().resolvedOptions().timeZone

export function now() {
  const date = new Date()
  if (chosenTz) return date.toLocaleString("sv", { timeZone: chosenTz }).replace(" ", "T").slice(0, 16)
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

/** 1 is Monday, 7 is Sunday. */
export const weekday = (day: string) => new Date(`${day}T00:00Z`).getUTCDay() || 7
export const startOfWeek = (day: string, firstDay: number) => addDays(day, -((weekday(day) - firstDay + 7) % 7))
export const startOfMonth = (day: string) => `${day.slice(0, 7)}-01`

export function addMonths(day: string, months: number) {
  const index = Number(day.slice(0, 4)) * 12 + Number(day.slice(5, 7)) - 1 + months
  const first = `${Math.floor(index / 12)}-${pad((index % 12) + 1)}-01`
  const last = new Date(Date.UTC(Math.floor(index / 12), (index % 12) + 1, 0)).getUTCDate()
  return addDays(first, Math.min(Number(day.slice(8, 10)), last) - 1)
}

/** `days` shows `count` days from the chosen one on, `two` two weeks in large boxes. */
export type View = "day" | "days" | "week" | "two" | "month" | "agenda"
export type RangeOptions = { firstDay: number; weekends?: boolean; count?: number }

/** `columns` is how many days of each week are shown. Without weekends a week starts on Monday, so they are its end. */
export function rangeOf(view: View, day: string, { firstDay, weekends = true, count = 3 }: RangeOptions) {
  const first = weekends ? firstDay : 1
  const columns = weekends ? 7 : 5
  if (view === "day") return { from: day, days: 1, columns: 1 }
  if (view === "days") return { from: day, days: count, columns: count }
  if (view === "agenda") return { from: day, days: count, columns }
  if (view === "week") return { from: startOfWeek(day, first), days: columns, columns }
  if (view === "two") return { from: startOfWeek(day, first), days: 14, columns }
  const from = startOfWeek(startOfMonth(day), first)
  const last = addDays(startOfMonth(addMonths(day, 1)), -1)
  // A month that starts on a weekend would begin with a week of other days only.
  const start = !weekends && addDays(from, columns) <= startOfMonth(day) ? addDays(from, 7) : from
  return { from: start, days: daysBetween(start, startOfWeek(last, first)) + 7, columns }
}
