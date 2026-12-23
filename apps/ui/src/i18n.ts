const de = {
  title: "Kalender", today: "Heute", previous: "Zurück", next: "Weiter", previousMonth: "Voriger Monat", nextMonth: "Nächster Monat", view: "Ansicht", day: "Tag", week: "Woche", month: "Monat",
  weekNumber: (n: number) => `KW ${n}`, newEvent: "Termin", newEventTitle: "Neuer Termin", untitled: "Ohne Titel", sidebar: "Seitenleiste",
  allDay: "Ganztägig", more: (n: number) => `+${n} weitere`, less: "Weniger", showDay: (day: string) => `${day} öffnen`, grid: "Termine",
  calendars: "Kalender", addCalendar: "Kalender hinzufügen", editCalendar: (name: string) => `${name} bearbeiten`, newCalendar: "Neuer Kalender",
  renameCalendar: "Kalender bearbeiten", name: "Name", color: "Farbe", hint: "Zieh im Raster, um deinen ersten Termin anzulegen.",
  event: "Termin bearbeiten", eventTitle: "Titel", addTitle: "Titel hinzufügen", from: "Von", to: "Bis", startDate: "Beginn, Datum", startTime: "Beginn, Uhrzeit",
  endDate: "Ende, Datum", endTime: "Ende, Uhrzeit", repeat: "Wiederholen", until: "Endet am", never: "Nie", onDate: "An einem Tag", ends: "Ende der Serie",
  calendar: "Kalender", location: "Ort", notes: "Notizen", save: "Speichern", cancel: "Abbrechen", delete: "Löschen", create: "Anlegen",
  endBeforeStart: "Das Ende liegt vor dem Beginn.", notSaved: "Diese Angaben lassen sich nicht speichern.",
  rules: { none: "Nie", daily: "Täglich", weekdays: "Montag bis Freitag", weekly: "Wöchentlich", biweekly: "Alle zwei Wochen", monthly: "Monatlich", yearly: "Jährlich", custom: "Eigene Regel" },
  changeSeries: "Serientermin ändern", deleteSeries: "Serientermin löschen", whichDates: "Welche Termine der Serie sind gemeint?",
  scope: { this: "Nur dieser Termin", following: "Dieser und alle folgenden", all: "Alle Termine" },
  created: "Termin angelegt", changed: "Termin geändert", deleted: "Termin gelöscht", undo: "Rückgängig",
  calendarCreated: "Kalender angelegt", calendarChanged: "Kalender geändert", calendarDeleted: (n: number) => (n ? `Kalender mit ${n} ${n === 1 ? "Termin" : "Terminen"} gelöscht` : "Kalender gelöscht"),
  offline: "Keine Verbindung zum Server. Neuer Versuch läuft.",
  waiting: (n: number) => (n === 1 ? "Eine Änderung wartet und wird gesendet, sobald er wieder da ist." : `${n} Änderungen warten und werden gesendet, sobald er wieder da ist.`),
  changedElsewhere: "Der Termin wurde inzwischen woanders geändert. Deine Eingaben sind noch da, bitte prüf sie und speichere erneut.", gone: "Der Termin wurde woanders gelöscht. Du kannst ihn mit deinen Angaben neu anlegen.",
  stale: "Der Termin wurde woanders geändert. Du siehst jetzt den neuen Stand.", refused: "Die Änderung wurde abgelehnt und zurückgenommen.",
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
  endDate: "End date", endTime: "End time", repeat: "Repeat", until: "Ends on", never: "Never", onDate: "On a date", ends: "End of series",
  calendar: "Calendar", location: "Location", notes: "Notes", save: "Save", cancel: "Cancel", delete: "Delete", create: "Create",
  endBeforeStart: "The end is before the start.", notSaved: "These details cannot be saved.",
  rules: { none: "Never", daily: "Daily", weekdays: "Monday to Friday", weekly: "Weekly", biweekly: "Every two weeks", monthly: "Monthly", yearly: "Yearly", custom: "Custom rule" },
  changeSeries: "Change recurring event", deleteSeries: "Delete recurring event", whichDates: "Which events of the series do you mean?",
  scope: { this: "Only this event", following: "This and all following", all: "All events" },
  created: "Event created", changed: "Event changed", deleted: "Event deleted", undo: "Undo",
  calendarCreated: "Calendar created", calendarChanged: "Calendar changed", calendarDeleted: (n) => (n ? `Calendar with ${n} ${n === 1 ? "event" : "events"} deleted` : "Calendar deleted"),
  offline: "No connection to the server. Trying again.",
  waiting: (n) => (n === 1 ? "One change is waiting and will be sent when it is back." : `${n} changes are waiting and will be sent when it is back.`),
  changedElsewhere: "The event was changed elsewhere. Your input is still here, please check it and save again.", gone: "The event was deleted elsewhere. You can create it again with your details.",
  stale: "The event was changed elsewhere. You now see the new version.", refused: "The change was refused and taken back.",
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
