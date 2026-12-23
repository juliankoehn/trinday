import { type CalendarEvent, type Task, viewTz } from "./core"
import { addDays, dayOf, daysBetween, minutesOf } from "./dates"
import { hasTime, parseQuick, whenOfQuick } from "./quick"
import { inView } from "./zones"

export type TaskEvent = CalendarEvent & { task: Task }
export const isTask = (event: CalendarEvent): event is TaskEvent => Boolean(event.task)
export type Group = "overdue" | "today" | "later" | "someday" | "done"

/** The day that counts: when it is planned, or else when it is due. */
export const dayOfTask = ({ task, when }: TaskEvent) => (task.planned ? dayOf(inView(when).start) : task.due)

export function groupTasks(events: Iterable<CalendarEvent>, today: string) {
  const groups: Record<Group, TaskEvent[]> = { overdue: [], today: [], later: [], someday: [], done: [] }
  for (const event of events) {
    if (!isTask(event)) continue
    const day = dayOfTask(event)
    const { done, due } = event.task
    groups[done ? "done" : (due && due < today) || (day && day < today) ? "overdue" : !day ? "someday" : day === today || due === today ? "today" : "later"].push(event)
  }
  for (const list of Object.values(groups)) list.sort((a, b) => (dayOfTask(a) ?? "").localeCompare(dayOfTask(b) ?? "") || a.title.localeCompare(b.title))
  return groups
}

/** "Bericht bis Freitag 2 h" has a day and a length. With a time it is planned right away. */
export function taskFrom(line: string, now: string, calendars: string[]) {
  const quick = parseQuick(line, now, calendars)
  // Tasks do not repeat, so the words for it stay readable.
  const title = quick.rule ? line.trim() : quick.title
  const planned = quick.start !== undefined
  const when = whenOfQuick(planned ? quick : { ...quick, day: undefined }, now, viewTz())
  const length = when.kind === "timed" ? lengthOf(when.start, when.end) : 0
  const task: Task = { done: false, planned, due: hasTime(quick) ? (quick.day ?? (planned ? dayOf(when.start) : null)) : null, minutes: planned ? length : (quick.length ?? 30) }
  return { title, location: quick.location, calendar: quick.calendar, task, when: planned ? when : ({ kind: "allDay", start: dayOf(now), end: addDays(dayOf(now), 1) } as const) }
}

export const lengthOf = (start: string, end: string) => Math.min(1440, Math.max(1, daysBetween(dayOf(start), dayOf(end)) * 1440 + minutesOf(end) - minutesOf(start)))
