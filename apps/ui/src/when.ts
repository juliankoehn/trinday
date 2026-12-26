// Apart from zones.ts, because guests get that without the calendar core.
import { convertTime, viewTz, type When } from "./core"

export const inZone = (when: When, tz: string): When => (when.kind === "allDay" || when.tz === tz ? when : { ...when, start: convertTime(when.start, when.tz, tz), end: convertTime(when.end, when.tz, tz), tz })
export const zoneOf = (when: When) => (when.kind === "timed" ? when.tz : undefined)
/** As the user's own clock shows it. */
export const inView = (when: When) => inZone(when, viewTz())
