import type { When } from "./core"
import { addDays, dayOf, minutesOf, timeAt, weekday } from "./dates"
import { fold } from "./search"

/** What a line like "Zahnarzt morgen 15 Uhr" or "Lunch with Ana Friday 1-2pm" says. */
export type Quick = {
  title: string
  location: string
  /** The calendar named after a #. */
  calendar?: string
  day?: string
  /** The last day of several. */
  lastDay?: string
  /** Minutes from midnight; the end may lie after it. */
  start?: number
  end?: number
  /** Length in minutes, when it was named. */
  length?: number
  rule: string | null
}

const DAYS = ["mo", "tu", "we", "th", "fr", "sa", "su"]
const LONG: Record<string, number> = {
  montag: 0, dienstag: 1, mittwoch: 2, donnerstag: 3, freitag: 4, samstag: 5, sonnabend: 5, sonntag: 6,
  monday: 0, tuesday: 1, wednesday: 2, thursday: 3, friday: 4, saturday: 5, sunday: 6,
}
/** Words like "do" or "so" mean other things too, so these only count after "am", "on" and the like. */
const SHORT: Record<string, number> = { mo: 0, di: 1, mi: 2, do: 3, fr: 4, sa: 5, so: 6, mon: 0, tue: 1, wed: 2, thu: 3, fri: 4, sat: 5, sun: 6 }
const MONTHS: [string, number][] = [
  ["januar", 1], ["februar", 2], ["marz", 3], ["april", 4], ["mai", 5], ["juni", 6], ["juli", 7], ["august", 8], ["september", 9], ["oktober", 10], ["november", 11], ["dezember", 12],
  ["january", 1], ["february", 2], ["march", 3], ["may", 5], ["june", 6], ["july", 7], ["october", 10], ["december", 12],
]
const month = (word: string) => MONTHS.find(([name]) => name.startsWith(fold(word)))?.[1]

const any = (names: object) => Object.keys(names).join("|")
const MONTH = "jan(?:uar|uary)?|feb(?:ruar|ruary)?|m[äa]r(?:z|ch)?|apr(?:il)?|mai|may|jun[ie]?|jul[iy]?|aug(?:ust)?|sep(?:t|tember)?|o[kc]t(?:ober)?|nov(?:ember)?|de[zc](?:ember)?"
const DATE = `(\\d{4})-(\\d\\d)-(\\d\\d)|(\\d{1,2})\\.\\s?(\\d{1,2})\\.(\\d{4}|\\d\\d(?![\\d:.]))?|(\\d{1,2})(?:\\.|st|nd|rd|th)?\\s(${MONTH})\\.?(?:\\s(\\d{4}))?|(${MONTH})\\.?\\s(\\d{1,2})(?![:.]\\d|\\s?(?:uhr|h|am|pm)(?![\\p{L}]))(?:st|nd|rd|th)?(?:,?\\s(\\d{4}))?`
const TO = "\\s?(?:-|–|bis(?: zum)?|to|until)\\s?"
const HOUR = "(\\d{1,2})(?:[:.](\\d\\d))?\\s?(uhr|h|am|pm)?"
const ON = "(?:(?:am|on|ab|vom|from|der|den|the)\\s)?"

/** A pattern of whole words. */
const words = (source: string) => new RegExp(`(?<![\\p{L}\\p{N}.:/])(?:${source})(?![\\p{L}\\p{N}])`, "iu")

function toDay(parts: (string | undefined)[], today: string): string | undefined {
  const [isoY, isoM, isoD, d1, m1, y1, d2, m2, y2, m3, d3, y3] = parts
  const m = Number(isoM ?? m1 ?? month(m2 ?? m3 ?? "") ?? 0)
  const d = Number(isoD ?? d1 ?? d2 ?? d3)
  const year = isoY ?? y1 ?? y2 ?? y3
  const make = (y: number) => `${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`
  const day = make(year ? Number(year.length === 2 ? `20${year}` : year) : Number(today.slice(0, 4)))
  const next = !year && day < today ? make(Number(today.slice(0, 4)) + 1) : day
  const time = Date.parse(`${next}T00:00Z`)
  return Number.isNaN(time) || new Date(time).toISOString().slice(0, 10) !== next ? undefined : next
}

const following = (today: string, index: number) => addDays(today, (index + 1 - weekday(today) + 7) % 7 || 7)

const clean = (text: string) =>
  text
    .replace(/\s+/g, " ")
    .replace(/\s+([,.])/g, "$1")
    .trim()
    .replace(/^(?:am|um|on|at|von|from|,)\s+|[\s,]+(?:am|um|on|at|von|from|ab|für|for|bis|to|by)$|[\s,]+$/giu, "")
    .trim()

/** A # only counts in front of the start of one of these calendar names. */
export function parseQuick(text: string, now: string, calendars: string[] = []): Quick {
  const today = dayOf(now)
  const found: Quick = { title: "", location: "", rule: null }
  let rest = ` ${text} `
  /** Hands the first match to `use` and cuts it out, unless `use` returns false. */
  const take = (source: string | RegExp, use: (match: string[]) => unknown) => {
    const match = rest.match(typeof source === "string" ? words(source) : source)
    if (!match || use([...match]) === false) return false
    rest = `${rest.slice(0, match.index)} ${rest.slice(match.index! + match[0].length)}`
    return true
  }

  take(/https?:\/\/\S+/, ([url]) => (found.location = url))
  take(/(?<=\s)#([\p{L}\p{N}_-]+)/u, ([, name]) => (found.calendar = calendars.find((one) => fold(one).startsWith(fold(name)))) !== undefined)

  // Repeats
  const every = "(?:jede[nrs]?|every|each)"
  const units: Record<string, string> = { tag: "DAILY", day: "DAILY", woche: "WEEKLY", week: "WEEKLY", monat: "MONTHLY", month: "MONTHLY", jahr: "YEARLY", year: "YEARLY" }
  const unit = (word: string) => Object.entries(units).find(([name]) => word.toLowerCase().startsWith(name))![1]
  take(`${every}\\s(?:(zweiten?|second|other|2\\.)\\s)?(${any(LONG)}|${any(SHORT)})`, ([, other, name]) => {
    const index = LONG[name.toLowerCase()] ?? SHORT[name.toLowerCase()]
    found.rule = `FREQ=WEEKLY${other ? ";INTERVAL=2" : ""};BYDAY=${DAYS[index].toUpperCase()}`
    found.day = weekday(today) === index + 1 ? today : following(today, index)
  }) ||
    take(`(?:alle|every)\\s(\\d{1,2})\\s(tage|wochen|monate|jahre|days|weeks|months|years)`, ([, n, name]) => (Number(n) ? (found.rule = `FREQ=${unit(name)}${Number(n) > 1 ? `;INTERVAL=${Number(n)}` : ""}`) : false)) ||
    take(`${every}\\s(tag|woche|monat|jahr|day|week|month|year)`, ([, name]) => (found.rule = `FREQ=${unit(name)}`)) ||
    take(`${every}\\s(?:morgen|mittag|abend|nacht|morning|evening|night)`, () => (found.rule = "FREQ=DAILY")) ||
    // At the start, "Daily" and the like are the names of meetings.
    take("täglich|(?<=\\S\\s+)daily", () => (found.rule = "FREQ=DAILY")) ||
    take("wöchentlich|(?<=\\S\\s+)weekly", () => (found.rule = "FREQ=WEEKLY")) ||
    take("monatlich|(?<=\\S\\s+)monthly", () => (found.rule = "FREQ=MONTHLY")) ||
    take("jährlich|(?<=\\S\\s+)yearly", () => (found.rule = "FREQ=YEARLY"))

  // Days
  const dated = (match: (string | undefined)[], at: number) => toDay(match.slice(at, at + 12), today)
  take(`${ON}(\\d{1,2})\\.${TO}(\\d{1,2})\\.\\s?(\\d{1,2})\\.(\\d{4})?`, ([, d1, d2, m, y]) => {
    const [first, last] = [d1, d2].map((d) => toDay([, , , d, m, y], today))
    if (!first || !last || last < first) return false
    ;[found.day, found.lastDay] = [first, last]
  }) ||
    take(`${ON}(?:${DATE})${TO}(?:${DATE})`, (match) => {
      const [first, last] = [dated(match, 1), dated(match, 13)]
      if (!first || !last || last < first) return false
      ;[found.day, found.lastDay] = [first, last]
    }) ||
    take(`${ON}(?:${DATE})`, (match) => (found.day = dated(match, 1)) !== undefined) ||
    take("übermorgen|day after tomorrow", () => (found.day = addDays(today, 2))) ||
    // "Morgen" is also the morning: "morgen früh" is tomorrow, "am Morgen" is not.
    take("(?<!am\\s)(?:morgen|tomorrow)", () => (found.day = addDays(today, 1))) ||
    take("heute|today", () => (found.day = today)) ||
    take("in\\s(\\d{1,3}|einem|einer|a|one)\\s(tag(?:en)?|wochen?|days?|weeks?)", ([, n, name]) => (found.day = addDays(today, (Number(n) || 1) * (unit(name) === "DAILY" ? 1 : 7)))) ||
    take(`(?:(?:am|on|next|this|kommenden|nächsten|nächster|diesen)\\s)?(${any(LONG)})`, ([, name]) => (found.rule?.includes("BYDAY") ? false : (found.day = following(today, LONG[name.toLowerCase()])))) ||
    take(`(?:am|on|next|this|kommenden|nächsten|diesen)\\s(${any(SHORT)})\\.?`, ([, name]) => (found.day = following(today, SHORT[name.toLowerCase()])))

  // Times
  const minutes = (hour: string, minute = "0", suffix = "", late = false) => {
    let h = Number(hour)
    const half = suffix.toLowerCase()
    if (half === "am" || half === "pm") {
      if (h < 1 || h > 12) return
      h = (h % 12) + (half === "pm" ? 12 : 0)
    } else if (late && !half && h >= 1 && h <= 6) h += 12
    return h <= 24 && Number(minute) < 60 && h * 60 + Number(minute) <= 1440 ? h * 60 + Number(minute) : undefined
  }
  const span = (match: string[], sure: boolean) => {
    const [, h1, m1, s1, h2, m2, s2] = match
    if (!sure && !m1 && !m2 && !s1 && !s2) return false
    const end = minutes(h2, m2, s2, sure)
    let start = minutes(h1, m1, s1 ?? s2, sure)
    // "11-1pm" starts in the morning.
    if (!s1 && s2?.toLowerCase() === "pm" && start !== undefined && end !== undefined && start > end) start = minutes(h1, m1, "am")
    if (start === undefined || end === undefined) return false
    ;[found.start, found.end] = [start, end <= start ? end + 1440 : end]
  }
  take(`(?:von|from)\\s${HOUR}${TO}${HOUR}`, (match) => span(match, true)) ||
    take(`(?:(?:um|at)\\s)?${HOUR}${TO}${HOUR}`, (match) => span(match, false)) ||
    take(`(?:um|at|ab)\\s${HOUR}`, ([, h, m, s]) => (found.start = minutes(h, m, s, true)) !== undefined) ||
    take("(\\d{1,2})(?::(\\d\\d)|\\.(\\d\\d)(?=\\suhr))(?:\\s?(uhr|am|pm))?", ([, h, m, m2, s]) => (found.start = minutes(h, m ?? m2, s)) !== undefined) ||
    take("(\\d{1,2})\\s?(uhr|am|pm)(?:\\s(\\d\\d))?", ([, h, s, m]) => (found.start = minutes(h, m, s)) !== undefined) ||
    take("(?:um\\s|at\\s)?(?:mittags?|noon)", () => (found.start = 720))

  take(`(?:(?:für|for)\\s)?(\\d{1,3}(?:[.,]\\d)?)\\s?(minuten?|mins?|minutes?|stunden?|std|hours?|h)\\.?`, ([, n, name]) => {
    const length = Math.round(Number(n.replace(",", ".")) * (/^m/i.test(name) ? 1 : 60))
    if (!length || length > 1440) return false
    found.length = length
  })
  if (found.start !== undefined && found.end === undefined && found.length) found.end = found.start + found.length

  // Last, so that a date behind the place still counts.
  take(/(?<=\s)@\s?(.+)$/, ([, place]) => (found.location = [clean(place), found.location].filter(Boolean).join(" ")))
  found.title = clean(rest)
  return found
}

export const hasTime = (quick: Quick) => quick.day !== undefined || quick.start !== undefined || quick.rule !== null

/** Where it goes in the calendar. A time alone means the next one, a day alone the whole day. */
export function whenOfQuick(quick: Quick, now: string, tz: string): When {
  const today = dayOf(now)
  const { start, end, lastDay } = quick
  if (start === undefined) {
    if (quick.length || !hasTime(quick)) {
      const next = Math.min(1380, Math.ceil((minutesOf(now) + 1) / 30) * 30)
      const at = quick.day && quick.day !== today ? 540 : next
      return { kind: "timed", start: timeAt(quick.day ?? today, at), end: timeAt(quick.day ?? today, at + (quick.length ?? 60)), tz }
    }
    const day = quick.day ?? today
    return { kind: "allDay", start: day, end: addDays(lastDay ?? day, 1) }
  }
  const day = quick.day ?? (start <= minutesOf(now) ? addDays(today, 1) : today)
  const until = end ?? start + 60
  return { kind: "timed", start: timeAt(day, start), end: lastDay ? timeAt(lastDay, until) : timeAt(day, until), tz }
}
