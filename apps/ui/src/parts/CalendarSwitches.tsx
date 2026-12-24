import { useState } from "react"
import { ApiError, type Connection } from "../api"
import { t } from "../i18n"
import type { Store } from "../store"
import { Toggle } from "./Toggle"

type Props = { connection: Connection; store: Store; online: boolean; /** The name of the calendar new events go to. */ home?: string; onMessage: (text: string) => void }

/** Which calendars of an account show up here. */
export function CalendarSwitches({ connection, store, online, home, onMessage }: Props) {
  const [choosing, setChoosing] = useState(false)
  async function choose(calendar: string, chosen: boolean) {
    if (choosing) return
    setChoosing(true)
    try {
      await store.command(connection.id, { action: "choose", calendar, chosen })
    } catch (reason) {
      const kind = reason instanceof ApiError ? reason.kind : "unavailable"
      onMessage(kind === "refused" ? t.calendarInUse : kind === "stale" ? t.calendarWaiting : t.connectFailed)
    } finally {
      setChoosing(false)
    }
  }
  return (
    <ul className="max-h-96 overflow-y-auto">
      {(connection.calendars ?? []).map(({ id, name, shared, chosen }) => (
        <li key={id}>
          <label className="flex min-h-8 cursor-pointer items-center gap-2.5 phone:min-h-11">
            <Toggle label={name} disabled={!online} checked={chosen} onChange={(on) => void choose(id, on)} />
            <span className="truncate">{name}</span>
            {shared && <span className="shrink-0 text-mute">{t.shared}</span>}
            {chosen && name === home && <HomeBadge />}
          </label>
        </li>
      ))}
    </ul>
  )
}

export const HomeBadge = () => <span className="shrink-0 rounded-[5px] bg-hover px-1.5 py-0.5 text-xs font-medium">{t.newEventsHere}</span>
