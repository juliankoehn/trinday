import { addDays, clock, dayOf } from "../dates"
import { format, formatTime, t } from "../i18n"
import type { Item } from "./item"

export const time = (minutes: number) => formatTime(`2000-01-01T${clock(minutes)}`)

/** Title, day and time in words. The position in the grid says nothing to a screen reader. */
export function labelOf(item: Item, from: string) {
  const long = { weekday: "long", day: "numeric", month: "long" } as const
  const last = item.days ? item.days - 1 : Math.floor(item.endMin / 1440)
  const days = [format(addDays(from, item.day), long), ...(item.days && last ? [format(addDays(from, item.day + last), long)] : [])].join(" – ")
  return [item.title || t.untitled, days, item.days ? t.allDay : `${time(item.startMin)}–${time(item.endMin)}`].concat(item.done === undefined ? [] : [item.done ? t.taskDone : t.task], item.free ? [t.free] : [], item.private ? [t.private] : [], item.answer ? [t.invitationIs[item.answer]] : [], item.state ? [item.state === "issue" ? t.needsDecision : t.waits] : []).join(", ")
}

export function describeTime({ start, end, allDay }: { start: string; end: string; allDay: boolean }) {
  const date = { weekday: "short", day: "numeric", month: "long" } as const
  const last = allDay ? addDays(end, -1) : dayOf(end)
  const from = format(dayOf(start), date)
  if (allDay) return last === start ? from : `${from} – ${format(last, date)}`
  return last === dayOf(start) ? `${from}, ${formatTime(start)}–${formatTime(end)}` : `${from}, ${formatTime(start)} – ${format(last, date)}, ${formatTime(end)}`
}
