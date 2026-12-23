import { convertTime, viewTz, type When } from "./core"

export const zones = Intl.supportedValuesOf("timeZone")
export const cityOf = (zone: string) => zone.slice(zone.lastIndexOf("/") + 1).replaceAll("_", " ")

const offsets = new Map<string, string>()
/** Like "GMT+1", as it is now. */
export function offsetOf(zone: string) {
  if (!offsets.has(zone)) offsets.set(zone, new Intl.DateTimeFormat("en", { timeZone: zone, timeZoneName: "shortOffset" }).formatToParts().find((part) => part.type === "timeZoneName")!.value)
  return offsets.get(zone)!
}

export const inZone = (when: When, tz: string): When => (when.kind === "allDay" || when.tz === tz ? when : { ...when, start: convertTime(when.start, when.tz, tz), end: convertTime(when.end, when.tz, tz), tz })
export const zoneOf = (when: When) => (when.kind === "timed" ? when.tz : undefined)
/** As the user's own clock shows it. */
export const inView = (when: When) => inZone(when, viewTz())
