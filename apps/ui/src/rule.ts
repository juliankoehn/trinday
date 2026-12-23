import { addDays } from "./dates"
import { format, t } from "./i18n"

/** Monday first, as in RFC 5545. */
export const WEEKDAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"] as const
export type Weekday = (typeof WEEKDAYS)[number]
export type Unit = "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY"
export type End = { kind: "never" } | { kind: "date"; day: string } | { kind: "count"; count: number }
/** `nth` is for months: the first to fourth weekday, or -1 for the last one. */
export type Nth = { n: number; day: Weekday }
export type Repeat = { every: number; unit: Unit; days: Weekday[]; nth?: Nth; end: End }

const MONDAY = "2026-01-05"
export const weekdayOf = (day: string) => WEEKDAYS[(new Date(`${day}T00:00Z`).getUTCDay() + 6) % 7]
export const weekdayName = (day: Weekday, weekday: "short" | "long" | "narrow") => format(addDays(MONDAY, WEEKDAYS.indexOf(day)), { weekday })

/** The ways a month can name this day. */
export function nthOf(day: string): Nth[] {
  const n = Math.ceil(Number(day.slice(8)) / 7)
  const last = addDays(day, 7).slice(0, 7) !== day.slice(0, 7)
  return [...(n < 5 ? [{ n, day: weekdayOf(day) }] : []), ...(last ? [{ n: -1, day: weekdayOf(day) }] : [])]
}

/** The last day of the rule on the clock of its zone, or null when it has no end date. */
function untilOf(value: string, timeZone?: string) {
  const [, year, month, day, time] = value.match(/^(\d{4})(\d\d)(\d\d)(?:T(\d{6}))?/) ?? []
  if (!year) return null
  if (!time || !value.endsWith("Z")) return `${year}-${month}-${day}`
  return new Intl.DateTimeFormat("sv", { timeZone }).format(new Date(`${year}-${month}-${day}T${time.slice(0, 2)}:${time.slice(2, 4)}Z`))
}

/** `anchor` is a day of the series and `zone` the one its times are in, or else the user's. Returns null for a rule the editor cannot show in full. */
export function parseRule(rule: string, anchor: string, zone?: string): Repeat | null {
  const { FREQ, INTERVAL, BYDAY, COUNT, UNTIL, WKST, ...rest } = Object.fromEntries(rule.split(";").map((part) => part.split("=")))
  if (!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].includes(FREQ) || Object.keys(rest).length) return null
  const repeat: Repeat = { every: Number(INTERVAL ?? 1), unit: FREQ as Unit, days: [weekdayOf(anchor)], end: { kind: "never" } }
  if (WKST && WKST !== "MO" && repeat.every > 1) return null
  if (COUNT) repeat.end = { kind: "count", count: Number(COUNT) }
  if (UNTIL) {
    const day = untilOf(UNTIL, zone)
    if (!day) return null
    repeat.end = { kind: "date", day }
  }
  if (!BYDAY) return repeat
  if (FREQ === "WEEKLY") {
    const days = BYDAY.split(",") as Weekday[]
    return days.every((day) => WEEKDAYS.includes(day)) ? { ...repeat, days } : null
  }
  const [, n, day] = (FREQ === "MONTHLY" && BYDAY.match(/^(-1|[1-4])(MO|TU|WE|TH|FR|SA|SU)$/)) || []
  return n ? { ...repeat, nth: { n: Number(n), day: day as Weekday } } : null
}

export function writeRule({ every, unit, days, nth, end }: Repeat, anchor: string) {
  const parts = [`FREQ=${unit}`]
  if (every > 1) parts.push(`INTERVAL=${every}`)
  // Without BYDAY the rule follows the event when it moves to another day.
  if (unit === "WEEKLY" && !(days.length === 1 && days[0] === weekdayOf(anchor))) parts.push(`BYDAY=${WEEKDAYS.filter((day) => days.includes(day))}`)
  if (unit === "MONTHLY" && nth) parts.push(`BYDAY=${nth.n}${nth.day}`)
  if (end.kind === "count") parts.push(`COUNT=${end.count}`)
  if (end.kind === "date") parts.push(`UNTIL=${end.day.replaceAll("-", "")}`)
  return parts.join(";")
}

const nthName = ({ n, day }: Nth) => t.onNth(t.nth[n < 0 ? 4 : n - 1], weekdayName(day, "long"))
export const monthlyName = (anchor: string, nth?: Nth) => t.every(1, "MONTHLY") + (nth ? nthName(nth) : t.onMonthday(Number(anchor.slice(8))))

export function describeRule(rule: string, anchor: string, zone?: string) {
  const repeat = parseRule(rule, anchor, zone)
  if (!repeat) return t.ownRule
  const { every, unit, days, nth, end } = repeat
  const workdays = unit === "WEEKLY" && WEEKDAYS.slice(0, 5).every((day) => days.includes(day)) && days.length === 5
  const on = {
    DAILY: "",
    WEEKLY: workdays ? "" : t.onDays(days.length === 1 ? weekdayName(days[0], "long") : WEEKDAYS.filter((day) => days.includes(day)).map((day) => weekdayName(day, "short")).join(", ")),
    MONTHLY: nth ? nthName(nth) : t.onMonthday(Number(anchor.slice(8))),
    YEARLY: t.onDays(format(anchor, { day: "numeric", month: "long" })),
  }[unit]
  const until = end.kind === "date" ? t.untilDay(format(end.day, { dateStyle: "medium" })) : end.kind === "count" ? t.times(end.count) : ""
  return (workdays && every === 1 ? t.workdays : t.every(every, unit) + (workdays ? t.onDays(t.workdays) : on)) + until
}

/** What the repeat menu offers for this day. */
export function presets(anchor: string) {
  const plain = (unit: Unit, over: Partial<Repeat> = {}) => writeRule({ every: 1, unit, days: [weekdayOf(anchor)], end: { kind: "never" }, ...over }, anchor)
  return [
    plain("DAILY"),
    plain("WEEKLY"),
    plain("WEEKLY", { days: WEEKDAYS.slice(0, 5) }),
    plain("WEEKLY", { every: 2 }),
    plain("MONTHLY"),
    ...nthOf(anchor).map((nth) => plain("MONTHLY", { nth })),
    plain("YEARLY"),
  ]
}

/** Keeps "every second Tuesday of the month" true when a new event moves to another day. */
export function follow(rule: string | null, from: string, to: string, zone?: string) {
  const repeat = rule && parseRule(rule, from, zone)
  if (!repeat) return rule
  if (repeat.nth) {
    const options = nthOf(to)
    return writeRule({ ...repeat, nth: options.find(({ n }) => n === repeat.nth!.n) ?? options[0] }, to)
  }
  if (repeat.unit !== "WEEKLY" || repeat.days.includes(weekdayOf(to))) return writeRule(repeat, to)
  return writeRule({ ...repeat, days: [...repeat.days.filter((day) => day !== weekdayOf(from)), weekdayOf(to)] }, to)
}
