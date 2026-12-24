import type { Setup } from "./booking/api"
import { type CalendarEvent, icalOf } from "./core"
import type { Account, ExportFile } from "./shell"
import type { Connection } from "./api"
import type { Data } from "./store"

const LONGEST_NAME = 60

/** File systems and other programs dislike some characters. */
const plain = (name: string) =>
  [...name.replace(/[/\\:*?"<>|\p{Cc}]/gu, "-").replace(/^[.\s]+/, "")].slice(0, LONGEST_NAME).join("").trim() || "calendar"

/** One iCalendar file for each calendar, and a file with everything exactly as it is stored. `failed` events are only in the latter. */
export function exportFiles({ calendars, events, connections = [] }: Data & { connections?: Connection[] }, account: Account | undefined, at: Date, booking?: Setup): { files: ExportFile[]; failed: number } {
  const groups = new Map<string, CalendarEvent[]>([...calendars.keys()].map((id) => [id, []]))
  for (const event of events.values()) groups.get(event.calendarId)?.push(event)
  const used = new Set<string>()
  let failed = 0
  const files = [...calendars.values()].map((calendar) => {
    const base = plain(calendar.name)
    let name = base
    for (let n = 2; used.has(name.toLowerCase()); n++) name = `${base} (${n})`
    used.add(name.toLowerCase())
    const file = icalOf(calendar.name, groups.get(calendar.id)!, at.getTime())
    failed += file.failed.length
    return { name: `${name}.ics`, text: file.text }
  })
  const all = { exportedAt: at.toISOString(), account: account && { name: account.name, email: account.email }, ...(booking && { booking }), connections: connections.map(({ id, provider, account }) => ({ id, provider, account })), calendars: [...calendars.values()], events: [...events.values()] }
  return { files: [...files, { name: "calendar.json", text: JSON.stringify(all, null, 2) }], failed }
}
