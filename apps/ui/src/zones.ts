export const zones = Intl.supportedValuesOf("timeZone")
export const cityOf = (zone: string) => zone.slice(zone.lastIndexOf("/") + 1).replaceAll("_", " ")

const offsets = new Map<string, string>()
/** Like "GMT+1", now or at another time. */
export function offsetOf(zone: string, at?: string) {
  const key = `${zone}|${at ?? ""}`
  if (!offsets.has(key)) offsets.set(key, new Intl.DateTimeFormat("en", { timeZone: zone, timeZoneName: "shortOffset" }).formatToParts(at ? new Date(at) : undefined).find((part) => part.type === "timeZoneName")!.value)
  return offsets.get(key)!
}
