import type { Unit } from "./rule"

const de = {
  title: "Kalender", today: "Heute", previous: "Zurück", next: "Weiter", previousMonth: "Voriger Monat", nextMonth: "Nächster Monat", view: "Ansicht", day: "Tag", week: "Woche", month: "Monat",
  weekNumber: (n: number) => `KW ${n}`, newEvent: "Termin", newEventTitle: "Neuer Termin", untitled: "Ohne Titel", sidebar: "Seitenleiste",
  allDay: "Ganztägig", more: (n: number) => `+${n} weitere`, less: "Weniger", showDay: (day: string) => `${day} öffnen`, grid: "Termine",
  calendars: "Kalender", addCalendar: "Kalender hinzufügen", editCalendar: (name: string) => `${name} bearbeiten`, newCalendar: "Neuer Kalender",
  renameCalendar: "Kalender bearbeiten", name: "Name", color: "Farbe", hint: "Zieh im Raster, um deinen ersten Termin anzulegen.",
  event: "Termin bearbeiten", eventTitle: "Titel", addTitle: "Titel hinzufügen", from: "Von", to: "Bis", startDate: "Beginn, Datum", startTime: "Beginn, Uhrzeit",
  endDate: "Ende, Datum", endTime: "Ende, Uhrzeit", repeat: "Wiederholen", ends: "Endet",
  calendar: "Kalender", location: "Ort", notes: "Notizen", save: "Speichern", cancel: "Abbrechen", delete: "Löschen", create: "Anlegen",
  endBeforeStart: "Das Ende liegt vor dem Beginn.", notSaved: "Diese Angaben lassen sich nicht speichern.",
  noRepeat: "Nie", customRepeat: "Benutzerdefinierte Wiederholung", custom: "Benutzerdefiniert …", ownRule: "Eigene Regel", workdays: "Montag bis Freitag",
  every: (n: number, unit: Unit) => (n === 1 ? { DAILY: "Täglich", WEEKLY: "Wöchentlich", MONTHLY: "Monatlich", YEARLY: "Jährlich" }[unit] : `Alle ${n} ${de.units(n, unit)}`),
  units: (n: number, unit: Unit): string => (n === 1 ? { DAILY: "Tag", WEEKLY: "Woche", MONTHLY: "Monat", YEARLY: "Jahr" } : { DAILY: "Tage", WEEKLY: "Wochen", MONTHLY: "Monate", YEARLY: "Jahre" })[unit],
  onDays: (days: string) => ` am ${days}`, onMonthday: (day: number) => ` am ${day}.`, onNth: (nth: string, day: string) => ` am ${nth} ${day}`,
  nth: ["ersten", "zweiten", "dritten", "vierten", "letzten"], untilDay: (day: string) => `, bis ${day}`, times: (n: number) => `, ${n}-mal`,
  repeatEvery: "Alle", repeatOn: "Wiederholen am", interval: "Abstand", unit: "Einheit", count: "Anzahl", dates: "Terminen", done: "Fertig", endDay: "Letzter Tag",
  endKinds: { never: "Nie", date: "Am", count: "Nach" }, less1: (name: string) => `${name} verringern`, more1: (name: string) => `${name} erhöhen`,
  changeSeries: "Serientermin ändern", deleteSeries: "Serientermin löschen", whichDates: "Welche Termine der Serie sind gemeint?",
  scope: { this: "Nur dieser Termin", following: "Dieser und alle folgenden", all: "Alle Termine" },
  created: "Termin angelegt", changed: "Termin geändert", deleted: "Termin gelöscht", undo: "Rückgängig",
  calendarCreated: "Kalender angelegt", calendarChanged: "Kalender geändert", calendarDeleted: (n: number) => (n ? `Kalender mit ${n} ${n === 1 ? "Termin" : "Terminen"} gelöscht` : "Kalender gelöscht"),
  offline: "Keine Verbindung zum Server.",
  waiting: (n: number) => (n === 1 ? "Eine Änderung ist auf diesem Gerät gespeichert und wird später gesendet." : `${n} Änderungen sind auf diesem Gerät gespeichert und werden später gesendet.`),
  notKept: "Schließ die App noch nicht: Deine Änderungen ließen sich auf diesem Gerät nicht speichern.",
  waits: "noch nicht gesendet", needsDecision: "braucht deine Entscheidung", show: "Ansehen", later: "Später",
  issues: (n: number) => (n === 1 ? "Eine Änderung braucht deine Entscheidung." : `${n} Änderungen brauchen deine Entscheidung.`),
  conflict: "Hier und woanders geändert", conflictText: "Beide Seiten haben dasselbe unterschiedlich geändert. Welche Fassung soll gelten?",
  refusedTitle: "Nicht gespeichert", refusedText: "Der Server hat diese Änderung abgelehnt. Sie ist nur auf diesem Gerät.",
  mine: "Deine Fassung", theirs: "Andere Fassung", keepMine: "Meine behalten", takeTheirs: "Andere übernehmen", retry: "Erneut versuchen", discard: "Verwerfen", isDeleted: "Gelöscht",
  changedDates: (n: number) => (n === 1 ? "Ein einzelner Termin geändert" : `${n} einzelne Termine geändert`),
  changedElsewhere: "Der Termin wurde inzwischen woanders geändert. Deine Eingaben sind noch da, bitte prüf sie und speichere erneut.", gone: "Der Termin wurde woanders gelöscht. Du kannst ihn mit deinen Angaben neu anlegen.",
  stale: "Der Termin wurde woanders geändert. Du siehst jetzt den neuen Stand.",
  unreadable: (n: number) => (n === 1 ? "Ein Termin lässt sich nicht anzeigen." : `${n} Termine lassen sich nicht anzeigen.`),
  colors: { blue: "Blau", green: "Grün", orange: "Orange", purple: "Violett", red: "Rot", teal: "Türkis", pink: "Rosa", gray: "Grau" },
}
const en: typeof de = {
  title: "Calendar", today: "Today", previous: "Previous", next: "Next", previousMonth: "Previous month", nextMonth: "Next month", view: "View", day: "Day", week: "Week", month: "Month",
  weekNumber: (n) => `Week ${n}`, newEvent: "Event", newEventTitle: "New event", untitled: "Untitled", sidebar: "Sidebar",
  allDay: "All day", more: (n) => `+${n} more`, less: "Less", showDay: (day) => `Open ${day}`, grid: "Events",
  calendars: "Calendars", addCalendar: "Add calendar", editCalendar: (name) => `Edit ${name}`, newCalendar: "New calendar",
  renameCalendar: "Edit calendar", name: "Name", color: "Colour", hint: "Drag in the grid to create your first event.",
  event: "Edit event", eventTitle: "Title", addTitle: "Add a title", from: "From", to: "To", startDate: "Start date", startTime: "Start time",
  endDate: "End date", endTime: "End time", repeat: "Repeat", ends: "Ends",
  calendar: "Calendar", location: "Location", notes: "Notes", save: "Save", cancel: "Cancel", delete: "Delete", create: "Create",
  endBeforeStart: "The end is before the start.", notSaved: "These details cannot be saved.",
  noRepeat: "Never", customRepeat: "Custom repeat", custom: "Custom …", ownRule: "Custom rule", workdays: "Monday to Friday",
  every: (n, unit) => (n === 1 ? { DAILY: "Daily", WEEKLY: "Weekly", MONTHLY: "Monthly", YEARLY: "Yearly" }[unit] : `Every ${n} ${en.units(n, unit)}`),
  units: (n, unit) => ({ DAILY: "day", WEEKLY: "week", MONTHLY: "month", YEARLY: "year" })[unit] + (n === 1 ? "" : "s"),
  onDays: (days) => ` on ${days}`, onMonthday: (day) => ` on day ${day}`, onNth: (nth, day) => ` on the ${nth} ${day}`,
  nth: ["first", "second", "third", "fourth", "last"], untilDay: (day) => `, until ${day}`, times: (n) => (n === 1 ? ", once" : `, ${n} times`),
  repeatEvery: "Every", repeatOn: "Repeat on", interval: "Interval", unit: "Unit", count: "Number of events", dates: "events", done: "Done", endDay: "Last day",
  endKinds: { never: "Never", date: "On", count: "After" }, less1: (name) => `Decrease ${name}`, more1: (name) => `Increase ${name}`,
  changeSeries: "Change recurring event", deleteSeries: "Delete recurring event", whichDates: "Which events of the series do you mean?",
  scope: { this: "Only this event", following: "This and all following", all: "All events" },
  created: "Event created", changed: "Event changed", deleted: "Event deleted", undo: "Undo",
  calendarCreated: "Calendar created", calendarChanged: "Calendar changed", calendarDeleted: (n) => (n ? `Calendar with ${n} ${n === 1 ? "event" : "events"} deleted` : "Calendar deleted"),
  offline: "No connection to the server.",
  waiting: (n) => (n === 1 ? "One change is saved on this device and will be sent later." : `${n} changes are saved on this device and will be sent later.`),
  notKept: "Do not close the app yet: your changes could not be saved on this device.",
  waits: "not sent yet", needsDecision: "needs your decision", show: "Show", later: "Later",
  issues: (n) => (n === 1 ? "One change needs your decision." : `${n} changes need your decision.`),
  conflict: "Changed here and elsewhere", conflictText: "Both sides changed the same thing in different ways. Which version should stay?",
  refusedTitle: "Not saved", refusedText: "The server refused this change. It is only on this device.",
  mine: "Your version", theirs: "Other version", keepMine: "Keep mine", takeTheirs: "Take the other", retry: "Try again", discard: "Discard", isDeleted: "Deleted",
  changedDates: (n) => (n === 1 ? "One single event changed" : `${n} single events changed`),
  changedElsewhere: "The event was changed elsewhere. Your input is still here, please check it and save again.", gone: "The event was deleted elsewhere. You can create it again with your details.",
  stale: "The event was changed elsewhere. You now see the new version.",
  unreadable: (n) => (n === 1 ? "One event cannot be shown." : `${n} events cannot be shown.`),
  colors: { blue: "Blue", green: "Green", orange: "Orange", purple: "Purple", red: "Red", teal: "Teal", pink: "Pink", gray: "Grey" },
}

export const locale = navigator.language
export const lang = locale.startsWith("de") ? "de" : "en"
export const t = lang === "de" ? de : en

type WeekInfo = { firstDay: number }
const info = new Intl.Locale(locale) as Intl.Locale & { getWeekInfo?(): WeekInfo; weekInfo?: WeekInfo }
/** 1 is Monday, 7 is Sunday. */
export const firstDay = (info.getWeekInfo?.() ?? info.weekInfo)?.firstDay ?? 1

const formats = new Map<string, Intl.DateTimeFormat>()
/** Formats a day or a local time. It is read as UTC so no zone can shift it. */
export function format(time: string, options: Intl.DateTimeFormatOptions) {
  const key = JSON.stringify(options)
  if (!formats.has(key)) formats.set(key, new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }))
  return formats.get(key)!.format(new Date(time.length === 10 ? `${time}T00:00Z` : `${time}Z`))
}
export const formatTime = (time: string) => format(time, { hour: "numeric", minute: "2-digit" })

export function isoWeek(day: string) {
  const date = new Date(`${day}T00:00Z`)
  date.setUTCDate(date.getUTCDate() + 4 - (date.getUTCDay() || 7))
  return Math.ceil(((date.getTime() - Date.UTC(date.getUTCFullYear(), 0, 1)) / 86_400_000 + 1) / 7)
}
