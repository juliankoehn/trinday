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

export function now() {
  const date = new Date()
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

export type View = "day" | "week" | "month"

export function rangeOf(view: View, day: string, firstDay: number) {
  if (view === "day") return { from: day, days: 1 }
  if (view === "week") return { from: startOfWeek(day, firstDay), days: 7 }
  const from = startOfWeek(startOfMonth(day), firstDay)
  const last = addDays(startOfMonth(addMonths(day, 1)), -1)
  return { from, days: daysBetween(from, startOfWeek(last, firstDay)) + 7 }
}
