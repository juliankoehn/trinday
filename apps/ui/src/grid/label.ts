import { addDays, clock } from "../dates"
import { format, formatTime, t } from "../i18n"
import type { Item } from "./item"

export const time = (minutes: number) => formatTime(`2000-01-01T${clock(minutes)}`)

/** Title, day and time in words. The position in the grid says nothing to a screen reader. */
export function labelOf(item: Item, from: string) {
  const long = { weekday: "long", day: "numeric", month: "long" } as const
  const last = item.days ? item.days - 1 : Math.floor(item.endMin / 1440)
  const days = [format(addDays(from, item.day), long), ...(item.days && last ? [format(addDays(from, item.day + last), long)] : [])].join(" – ")
  return [item.title || t.untitled, days, item.days ? t.allDay : `${time(item.startMin)}–${time(item.endMin)}`].join(", ")
}
