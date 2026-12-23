import type { Calendar } from "./api"
import { t } from "./i18n"
import type { Settings } from "./settings"

const DAY = 1440
export const TIMED = [0, 5, 10, 15, 30, 60, 120, DAY, 2 * DAY, 7 * DAY]
/** Nine in the morning, on the day itself or before. */
export const ALL_DAY = [-540, DAY - 540, 2 * DAY - 540, 7 * DAY - 540]
export const MAX_REMINDERS = 10

export function describeMinutes(minutes: number, allDay: boolean) {
  if (allDay) {
    const days = Math.max(0, Math.ceil(minutes / DAY))
    return t.remindDay(days, days * DAY - minutes)
  }
  if (minutes < 0) return t.remindAfter(-minutes)
  if (minutes === 0) return t.remindStart
  if (minutes % (7 * DAY) === 0) return t.remindBefore(minutes / (7 * DAY), "week")
  if (minutes % DAY === 0) return t.remindBefore(minutes / DAY, "day")
  return minutes % 60 === 0 ? t.remindBefore(minutes / 60, "hour") : t.remindBefore(minutes, "minute")
}

export const tidy = (reminders: number[]) => [...new Set(reminders)].sort((a, b) => a - b)

/** What a new event starts with: the calendar decides, or else the settings. */
export function defaultReminders(calendar: Calendar | undefined, settings: Settings, allDay: boolean) {
  const usual = allDay ? settings.remindAllDay : settings.remind
  return (allDay ? calendar?.allDayReminders : calendar?.reminders) ?? (usual === null ? [] : [usual])
}

/** Ten minutes before midnight is no use for a whole day, so the reminder changes with the kind of event. */
export const adapt = (reminders: number[], allDay: boolean) => (reminders.length ? [allDay ? -540 : 10] : [])
