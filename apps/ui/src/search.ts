import { type CalendarEvent, expand, type Occurrence } from "./core"
import { addDays, dayOf } from "./dates"

/** Ignores case and accents, so "cafe" finds "Café". */
export const fold = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replaceAll("ß", "ss")

type Texts = { title: string; location: string; notes: string }
function score(words: string[], { title, location, notes }: Texts) {
  const name = fold(title)
  const rest = fold(`${location}\n${notes}`)
  let total = 0
  for (const word of words) {
    const at = name.indexOf(word)
    if (at === 0 || (at > 0 && /[^\p{L}\p{N}]/u.test(name[at - 1]))) total += 3
    else if (at > 0) total += 2
    else if (rest.includes(word)) total += 1
    else return 0
  }
  return total / words.length
}

/** Tasks without a place on the calendar, open ones first. */
export function searchTasks(events: CalendarEvent[], query: string, limit = 10): CalendarEvent[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const matching = events.filter((event) => event.task && !event.task.planned && score(words, event))
  return matching.sort((a, b) => Number(a.task!.done) - Number(b.task!.done) || score(words, b) - score(words, a)).slice(0, limit)
}

const AHEAD = 400
const BACK = 1200

/** Each event once, at its next date or else its latest one. Good matches first, then what is closest to now. */
export function search(events: CalendarEvent[], query: string, now: string, limit = 20): Occurrence[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const matching = events.filter((event) => score(words, event) || event.exceptions.some((e) => e.details && score(words, e.details)))
  const today = dayOf(now)
  const best = new Map<string, Occurrence>()
  const collect = (from: string, to: string, left: CalendarEvent[], late: boolean) => {
    for (const o of expand(left, from, to).occurrences) {
      const over = o.end <= (o.allDay ? today : now)
      if (over !== late || !score(words, o)) continue
      const known = best.get(o.eventId)
      if (!known || (late ? o.start > known.start : o.start < known.start)) best.set(o.eventId, o)
    }
  }
  collect(today, addDays(today, AHEAD), matching, false)
  collect(addDays(today, -BACK), addDays(today, 1), matching.filter((event) => !best.has(event.id)), true)
  // Anything further away is a single date or a series that ended long ago.
  for (const event of matching.filter((event) => !best.has(event.id))) {
    const day = dayOf(event.when.start)
    const o = expand([event], addDays(day, -1), addDays(day, 2)).occurrences.find((o) => score(words, o))
    if (o) best.set(event.id, o)
  }
  const distance = (o: Occurrence) => Math.abs(Date.parse(dayOf(o.start)) - Date.parse(today)) + (o.start < now ? 1 : 0)
  return [...best.values()].sort((a, b) => Math.round(score(words, b)) - Math.round(score(words, a)) || distance(a) - distance(b) || a.start.localeCompare(b.start)).slice(0, limit)
}
