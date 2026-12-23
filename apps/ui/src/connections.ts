import type { Calendar } from "./api"
import type { CalendarEvent } from "./core"

/** Why an event can only be looked at, if so. The server decides the same. */
export const fixedBy = (event?: Pick<CalendarEvent, "locked">, calendar?: Calendar) => (calendar?.readOnly ? "calendar" : (event?.locked ?? undefined))
export type Fixed = NonNullable<ReturnType<typeof fixedBy>>

/** Not of an account somewhere else. Only these hold tasks and can be deleted. */
export const isOwn = (calendar: Calendar) => !calendar.connection
