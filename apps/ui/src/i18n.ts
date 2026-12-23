import { clock } from "./dates"
import type { Unit } from "./rule"

const de = {
  title: "Kalender", today: "Heute", previous: "Zurück", next: "Weiter", previousMonth: "Voriger Monat", nextMonth: "Nächster Monat", view: "Ansicht", day: "Tag", week: "Woche", month: "Monat",
  weekNumber: (n: number) => `KW ${n}`, newEvent: "Termin", newEventTitle: "Neuer Termin", untitled: "Ohne Titel", sidebar: "Seitenleiste",
  allDay: "Ganztägig", more: (n: number) => `+${n} weitere`, less: "Weniger", showDay: (day: string) => `${day} öffnen`, grid: "Termine",
  calendars: "Kalender", addCalendar: "Kalender hinzufügen", editCalendar: (name: string) => `${name} bearbeiten`, newCalendar: "Neuer Kalender",
  renameCalendar: "Kalender bearbeiten", name: "Name", color: "Farbe", hint: "Klick ins Raster oder zieh darin, um deinen ersten Termin anzulegen.",
  event: "Termin bearbeiten", eventTitle: "Titel", addTitle: "Titel hinzufügen", from: "Von", to: "Bis", startDate: "Beginn, Datum", startTime: "Beginn, Uhrzeit",
  endDate: "Ende, Datum", endTime: "Ende, Uhrzeit", repeat: "Wiederholen", ends: "Endet",
  calendar: "Kalender", location: "Ort", notes: "Notizen", save: "Speichern", cancel: "Abbrechen", delete: "Löschen", create: "Anlegen",
  endBeforeStart: "Das Ende liegt vor dem Beginn.", notSaved: "Diese Angaben lassen sich nicht speichern.", notMoved: "Dorthin lässt sich der Termin nicht verschieben.",
  noRepeat: "Nie", customRepeat: "Benutzerdefinierte Wiederholung", custom: "Benutzerdefiniert …", ownRule: "Eigene Regel", workdays: "Montag bis Freitag",
  every: (n: number, unit: Unit) => (n === 1 ? { DAILY: "Täglich", WEEKLY: "Wöchentlich", MONTHLY: "Monatlich", YEARLY: "Jährlich" }[unit] : `Alle ${n} ${de.units(n, unit)}`),
  units: (n: number, unit: Unit): string => (n === 1 ? { DAILY: "Tag", WEEKLY: "Woche", MONTHLY: "Monat", YEARLY: "Jahr" } : { DAILY: "Tage", WEEKLY: "Wochen", MONTHLY: "Monate", YEARLY: "Jahre" })[unit],
  onDays: (days: string) => ` am ${days}`, onMonthday: (day: number) => ` am ${day}.`, onNth: (nth: string, day: string) => ` am ${nth} ${day}`,
  nth: ["ersten", "zweiten", "dritten", "vierten", "letzten"], untilDay: (day: string) => `, bis ${day}`, times: (n: number) => `, ${n}-mal`,
  pickDate: (name: string) => `${name} auswählen`,
  repeatEvery: "Wiederholen alle", repeatOn: "Wiederholen am", interval: "Abstand", unit: "Einheit", count: "Anzahl", dates: "Terminen", done: "Fertig", endDay: "Letzter Tag",
  endKinds: { never: "Nie", date: "Am", count: "Nach" }, less1: (name: string) => `${name} verringern`, more1: (name: string) => `${name} erhöhen`,
  changeSeries: "Serientermin ändern", deleteSeries: "Serientermin löschen", whichDates: "Welche Termine der Serie sind gemeint?",
  scope: { this: "Nur dieser Termin", following: "Dieser und alle folgenden", all: "Alle Termine" },
  created: "Termin angelegt", changed: "Termin geändert", deleted: "Termin gelöscht", undo: "Rückgängig",
  calendarCreated: "Kalender angelegt", calendarChanged: "Kalender geändert", calendarDeleted: (n: number) => (n ? `Kalender mit ${n} ${n === 1 ? "Termin" : "Terminen"} gelöscht` : "Kalender gelöscht"),
  offline: "Offline", signedOut: "Abgemeldet", signIn: "Anmelden", signInText: "Melde dich an, um deine Kalender zu sehen. Dafür öffnet sich dein Browser.", signInWaiting: "Im Browser geht es weiter.", signInAgain: "Browser erneut öffnen",
  signInDone: "Du bist angemeldet und kannst zum Kalender zurückkehren.", signInCancelled: "Die Anmeldung wurde abgebrochen.", signInNotKept: "Der Schlüsselbund ist nicht erreichbar. Beim nächsten Start musst du dich neu anmelden.",
  signInFailures: { denied: "Die Anmeldung wurde abgelehnt.", timeout: "Die Anmeldung hat zu lange gedauert.", unavailable: "Der Anmeldedienst ist nicht erreichbar.", failed: "Die Anmeldung hat nicht geklappt." },
  signOut: "Abmelden", signOutText: "Entfernt deine Kalender von diesem Gerät. Auf dem Server bleiben sie erhalten.", signOutUnsent: (n: number) => `${n === 1 ? "Eine Änderung ist" : `${n} Änderungen sind`} noch nicht auf dem Server und ${n === 1 ? "geht" : "gehen"} verloren.`, signOutFailed: "Abmelden nicht möglich, weil der Schlüsselbund nicht erreichbar ist.",
  signedInAs: "Angemeldet als", account: (name: string) => `Konto: ${name}`, noEmail: "Angemeldet", otherAccount: "Anderes Konto", otherAccountText: (n: number) => `Auf diesem Gerät ${n === 1 ? "wartet noch eine Änderung" : `warten noch ${n} Änderungen`} eines anderen Kontos. Melde dich dort an, damit sie nicht verloren ${n === 1 ? "geht" : "gehen"}.`, discardOther: "Verwerfen und fortfahren",
  waiting: (n: number) => (n === 1 ? "1 Änderung auf diesem Gerät gespeichert" : `${n} Änderungen auf diesem Gerät gespeichert`),
  notKept: "Änderungen nicht gespeichert, App bitte offen lassen",
  waits: "noch nicht gesendet", needsDecision: "braucht deine Entscheidung", later: "Später",
  issues: (n: number) => (n === 1 ? "1 Änderung braucht dich" : `${n} Änderungen brauchen dich`),
  conflict: "Hier und woanders geändert", conflictText: "Beide Seiten haben dasselbe unterschiedlich geändert. Welche Fassung soll gelten?",
  refusedTitle: "Nicht gespeichert", refusedText: "Der Server hat diese Änderung abgelehnt. Sie ist nur auf diesem Gerät.",
  mine: "Deine Fassung", theirs: "Andere Fassung", keepMine: "Meine behalten", takeTheirs: "Andere übernehmen", retry: "Erneut versuchen", discard: "Verwerfen", isDeleted: "Gelöscht",
  changedDates: (n: number) => (n === 1 ? "Ein einzelner Termin geändert" : `${n} einzelne Termine geändert`),
  changedElsewhere: "Der Termin wurde inzwischen woanders geändert. Deine Eingaben sind noch da, bitte prüf sie und speichere erneut.", gone: "Der Termin wurde woanders gelöscht. Du kannst ihn mit deinen Angaben neu anlegen.",
  stale: "Der Termin wurde woanders geändert. Du siehst jetzt den neuen Stand.",
  unreadable: (n: number) => (n === 1 ? "Ein Termin lässt sich nicht anzeigen." : `${n} Termine lassen sich nicht anzeigen.`),
  gone1: "Diesen Termin gibt es nicht mehr.", controlKey: "Strg", reminder: "Erinnerung", addReminder: "Erinnerung hinzufügen", noReminder: "Keine", remindStart: "Zu Beginn", remindAfter: (n: number) => `${n} Min. nach Beginn`,
  remindBefore: (n: number, unit: "minute" | "hour" | "day" | "week") => `${n} ${{ minute: "Min.", hour: "Std.", day: n === 1 ? "Tag" : "Tage", week: n === 1 ? "Woche" : "Wochen" }[unit]} vorher`,
  remindDay: (days: number, minutes: number): string => `${days === 0 ? "Am selben Tag" : days === 7 ? "1 Woche vorher" : days === 1 ? "Am Vortag" : `${days} Tage vorher`}, ${formatTime(`2000-01-01T${clock(minutes)}`)}`,
  areas: "Bereiche", sections: { general: "Allgemein", events: "Termine", keys: "Tastenkürzel", account: "Konto" }, joinWith: (service: string) => `Mit ${service} beitreten`,
  keys: [
    ["N", "Neuer Termin"], ["Strg K", "Suchen, eintragen und Befehle"], ["Strg Z", "Rückgängig"], ["Entf", "Ausgewählten Termin löschen"], ["J", "Laufendem Videogespräch beitreten"],
    ["T", "Tag"], ["W", "Woche"], ["M", "Monat"], ["A", "Agenda"], ["X", "Zwei Wochen"], ["Strg 1 bis 9", "So viele Tage zeigen"], ["H", "Heute"], ["← →", "Zurück und weiter"], ["Umschalt + ← →", "Um einen Tag weiter"], ["+ −", "Stunden größer oder kleiner, auch mit Strg + Mausrad"],
    ["1 bis 9, 0", "Kalendergruppe zeigen, alle zeigen"], ["Strg C, Strg V", "Termin unter der Maus kopieren, dort einfügen"], ["Strg D", "Termin duplizieren"], ["Strg + Ziehen", "Kopie ablegen"],
    ["Alt + Pfeile", "Ausgewählten Termin verschieben"], ["Alt + Umschalt + Pfeile", "Dauer ändern"], ["U", "Aufgaben"], ["G", "Zum Kalender"], ["Strg ,", "Einstellungen"], ["?", "Tastenkürzel"], ["Strg Q", "App beenden"],
  ],
  join: "Beitreten", joinNamed: (title: string) => `Beitreten: ${title}`, services: { meet: "Google Meet", teams: "Microsoft Teams", zoom: "Zoom", jitsi: "Jitsi" }, noMeeting: "Gerade läuft kein Termin mit Videolink.",
  palette: "Suche und Befehle", palettePlaceholder: "Suchen oder eintragen, zum Beispiel: Zahnarzt morgen 15 Uhr", nothingFound: "Nichts gefunden.", commands: "Befehle", toggleSidebar: "Seitenleiste ein- oder ausblenden",
  settings: "Einstellungen", close: "Schließen", appearance: "Darstellung", themes: { light: "Hell", dark: "Dunkel", system: "System" },
  defaultReminder: "Erinnerung für neue Termine", defaultReminderText: "Gilt für Termine mit Uhrzeit.",
  notifications: "Benachrichtigungen", notificationsText: "Dieser Rechner zeigt Erinnerungen an.", background: "Im Hintergrund weiterlaufen", backgroundText: "Erinnert auch bei geschlossenem Fenster. Strg Q beendet die App.",
  previewSetting: "Vorschau", previewText: "Details zeigen, wenn die Maus auf einem Termin ruht.",
  openApp: "Kalender öffnen", quit: "Beenden", stillRunning: "Der Kalender läuft weiter und erinnert dich. Mit Strg Q beendest du ihn ganz.", notQuit: "Es gibt Änderungen, die sonst verloren gehen. Bitte lass die App offen.",
  two: "2 Wochen", agenda: "Agenda", days: (n: number) => (n === 1 ? "1 Tag" : `${n} Tage`), weekends: "Wochenenden", weekendsText: "Samstag und Sonntag in Woche und Monat zeigen.", hideWeekends: "Wochenenden ausblenden", showWeekends: "Wochenenden einblenden",
  noEvents: "Keine Termine in dieser Zeit.", moreDays: "Weitere Tage laden", untilDate: (day: string) => `bis ${day}`,
  zone: "Zeitzone", searchZone: "Stadt oder Zeitzone suchen", zones: "Weitere Zeitzonen", zonesText: "Stehen links neben der eigenen Uhrzeit.", addZone: "Zeitzone hinzufügen", removeZone: (city: string) => `${city} entfernen`, elsewhere: (time: string, city: string) => `In ${city}: ${time}`,
  calendarReminders: "Erinnerung für neue Termine", withTime: "Mit Uhrzeit", asInSettings: "Wie in den Einstellungen", allDayReminder: "Erinnerung für ganztägige Termine", allDayReminderText: "Einzelne Kalender können davon abweichen.",
  sets: "Gruppen", setsText: "Die Taste mit der Nummer zeigt nur diese Kalender, 0 zeigt alle.", set: (n: number) => `Gruppe ${n}`, all: "Alle", allCalendars: "Alle Kalender", emptySet: (n: number) => `In Gruppe ${n} ist noch kein Kalender. Du ordnest sie beim Bearbeiten eines Kalenders zu.`,
  tasks: "Aufgaben", closeTasks: "Aufgaben schließen", toggleTasks: "Aufgaben ein- oder ausblenden", addTask: "Aufgabe hinzufügen", addTaskHint: "Zum Beispiel: Bericht bis Freitag 2 h", addAsTask: "Als Aufgabe eintragen", addHeading: "Eintragen", editTask: "Aufgabe bearbeiten",
  noTasks: "Noch keine Aufgaben. Zieh eine Aufgabe in den Kalender, um Zeit dafür einzuplanen.", taskGroups: { overdue: "Überfällig", today: "Heute", later: "Demnächst", someday: "Ohne Datum", done: "Erledigt" }, doneTasks: (n: number) => `Erledigt (${n})`,
  due: "Fällig", addDue: "Datum hinzufügen", removeDue: "Datum entfernen", dueOn: (day: string) => `Fällig ${day}`, length: "Dauer", duration: (n: number) => (n < 60 ? `${n} Min.` : `${Math.floor(n / 60)} Std.${n % 60 ? ` ${n % 60} Min.` : ""}`), markDone: (title: string) => `${title} erledigt`,
  finish: "Als erledigt markieren", reopen: "Wieder öffnen", unplan: "Aus dem Kalender nehmen", planned: "Aufgabe eingeplant", unplanned: "Aufgabe aus dem Kalender genommen", taskIsDone: "Aufgabe erledigt", taskCreated: "Aufgabe angelegt", taskChanged: "Aufgabe geändert", taskDeleted: "Aufgabe gelöscht",
  actions: "Aktionen", deleteKey: "Entf", calendarColor: "Farbe des Kalenders", showAs: "Anzeigen als", busy: "Belegt", free: "Frei", visibility: "Sichtbarkeit", normal: "Normal", private: "Privat", task: "Aufgabe", taskDone: "Erledigte Aufgabe",
  edit: "Bearbeiten", duplicate: "Duplizieren", copy: "Kopieren", paste: "Einfügen", copied: "Termin kopiert", makeFree: "Als frei anzeigen", makeBusy: "Als belegt anzeigen", makePrivate: "Als privat markieren", makeNormal: "Nicht mehr privat",
  colors: { blue: "Blau", green: "Grün", orange: "Orange", purple: "Violett", red: "Rot", teal: "Türkis", pink: "Rosa", gray: "Grau" },
}
const en: typeof de = {
  title: "Calendar", today: "Today", previous: "Previous", next: "Next", previousMonth: "Previous month", nextMonth: "Next month", view: "View", day: "Day", week: "Week", month: "Month",
  weekNumber: (n) => `Week ${n}`, newEvent: "Event", newEventTitle: "New event", untitled: "Untitled", sidebar: "Sidebar",
  allDay: "All day", more: (n) => `+${n} more`, less: "Less", showDay: (day) => `Open ${day}`, grid: "Events",
  calendars: "Calendars", addCalendar: "Add calendar", editCalendar: (name) => `Edit ${name}`, newCalendar: "New calendar",
  renameCalendar: "Edit calendar", name: "Name", color: "Colour", hint: "Click or drag in the grid to create your first event.",
  event: "Edit event", eventTitle: "Title", addTitle: "Add a title", from: "From", to: "To", startDate: "Start date", startTime: "Start time",
  endDate: "End date", endTime: "End time", repeat: "Repeat", ends: "Ends",
  calendar: "Calendar", location: "Location", notes: "Notes", save: "Save", cancel: "Cancel", delete: "Delete", create: "Create",
  endBeforeStart: "The end is before the start.", notSaved: "These details cannot be saved.", notMoved: "The event cannot be moved there.",
  noRepeat: "Never", customRepeat: "Custom repeat", custom: "Custom …", ownRule: "Custom rule", workdays: "Monday to Friday",
  every: (n, unit) => (n === 1 ? { DAILY: "Daily", WEEKLY: "Weekly", MONTHLY: "Monthly", YEARLY: "Yearly" }[unit] : `Every ${n} ${en.units(n, unit)}`),
  units: (n, unit) => ({ DAILY: "day", WEEKLY: "week", MONTHLY: "month", YEARLY: "year" })[unit] + (n === 1 ? "" : "s"),
  onDays: (days) => ` on ${days}`, onMonthday: (day) => ` on day ${day}`, onNth: (nth, day) => ` on the ${nth} ${day}`,
  nth: ["first", "second", "third", "fourth", "last"], untilDay: (day) => `, until ${day}`, times: (n) => (n === 1 ? ", once" : `, ${n} times`),
  pickDate: (name) => `Pick ${name.toLowerCase()}`,
  repeatEvery: "Repeat every", repeatOn: "Repeat on", interval: "Interval", unit: "Unit", count: "Number of events", dates: "events", done: "Done", endDay: "Last day",
  endKinds: { never: "Never", date: "On", count: "After" }, less1: (name) => `Decrease ${name}`, more1: (name) => `Increase ${name}`,
  changeSeries: "Change recurring event", deleteSeries: "Delete recurring event", whichDates: "Which events of the series do you mean?",
  scope: { this: "Only this event", following: "This and all following", all: "All events" },
  created: "Event created", changed: "Event changed", deleted: "Event deleted", undo: "Undo",
  calendarCreated: "Calendar created", calendarChanged: "Calendar changed", calendarDeleted: (n) => (n ? `Calendar with ${n} ${n === 1 ? "event" : "events"} deleted` : "Calendar deleted"),
  offline: "Offline", signedOut: "Signed out", signIn: "Sign in", signInText: "Sign in to see your calendars. Your browser opens for that.", signInWaiting: "Continue in your browser.", signInAgain: "Open browser again",
  signInDone: "You are signed in and can go back to the calendar.", signInCancelled: "The sign-in was cancelled.", signInNotKept: "The keyring cannot be reached. You have to sign in again at the next start.",
  signInFailures: { denied: "The sign-in was refused.", timeout: "The sign-in took too long.", unavailable: "The sign-in service cannot be reached.", failed: "The sign-in did not work." },
  signOut: "Sign out", signOutText: "Removes your calendars from this device. They stay on the server.", signOutUnsent: (n: number) => `${n === 1 ? "One change is" : `${n} changes are`} not on the server yet and will be lost.`, signOutFailed: "Signing out is not possible because the keyring cannot be reached.",
  signedInAs: "Signed in as", account: (name: string) => `Account: ${name}`, noEmail: "Signed in", otherAccount: "Another account", otherAccountText: (n: number) => `${n === 1 ? "One change" : `${n} changes`} of another account still ${n === 1 ? "waits" : "wait"} on this device. Sign in there to keep ${n === 1 ? "it" : "them"}.`, discardOther: "Discard and continue",
  waiting: (n) => (n === 1 ? "1 change saved on this device" : `${n} changes saved on this device`),
  notKept: "Changes not saved, please keep the app open",
  waits: "not sent yet", needsDecision: "needs your decision", later: "Later",
  issues: (n) => (n === 1 ? "1 change needs you" : `${n} changes need you`),
  conflict: "Changed here and elsewhere", conflictText: "Both sides changed the same thing in different ways. Which version should stay?",
  refusedTitle: "Not saved", refusedText: "The server refused this change. It is only on this device.",
  mine: "Your version", theirs: "Other version", keepMine: "Keep mine", takeTheirs: "Take the other", retry: "Try again", discard: "Discard", isDeleted: "Deleted",
  changedDates: (n) => (n === 1 ? "One single event changed" : `${n} single events changed`),
  changedElsewhere: "The event was changed elsewhere. Your input is still here, please check it and save again.", gone: "The event was deleted elsewhere. You can create it again with your details.",
  stale: "The event was changed elsewhere. You now see the new version.",
  unreadable: (n) => (n === 1 ? "One event cannot be shown." : `${n} events cannot be shown.`),
  gone1: "This event no longer exists.", controlKey: "Ctrl", reminder: "Reminder", addReminder: "Add reminder", noReminder: "None", remindStart: "At the start", remindAfter: (n) => `${n} min after the start`,
  remindBefore: (n, unit) => `${n} ${{ minute: "min", hour: n === 1 ? "hour" : "hours", day: n === 1 ? "day" : "days", week: n === 1 ? "week" : "weeks" }[unit]} before`,
  remindDay: (days, minutes) => `${days === 0 ? "On the day" : days === 7 ? "1 week before" : days === 1 ? "The day before" : `${days} days before`}, ${formatTime(`2000-01-01T${clock(minutes)}`)}`,
  areas: "Areas", sections: { general: "General", events: "Events", keys: "Keyboard shortcuts", account: "Account" }, joinWith: (service) => `Join with ${service}`,
  keys: [
    ["N", "New event"], ["Ctrl K", "Search, add and commands"], ["Ctrl Z", "Undo"], ["Del", "Delete the selected event"], ["J", "Join the current call"],
    ["T", "Day"], ["W", "Week"], ["M", "Month"], ["A", "Agenda"], ["X", "Two weeks"], ["Ctrl 1 to 9", "Show that many days"], ["H", "Today"], ["← →", "Previous and next"], ["Shift + ← →", "One day on"], ["+ −", "Make the hours taller or shorter, also with Ctrl + wheel"],
    ["1 to 9, 0", "Show a set of calendars, show all"], ["Ctrl C, Ctrl V", "Copy the event under the pointer, paste there"], ["Ctrl D", "Duplicate the event"], ["Ctrl + drag", "Drop a copy"],
    ["Alt + arrows", "Move the selected event"], ["Alt + Shift + arrows", "Change its length"], ["U", "Tasks"], ["G", "Go to the calendar"], ["Ctrl ,", "Settings"], ["?", "Keyboard shortcuts"], ["Ctrl Q", "Quit the app"],
  ],
  join: "Join", joinNamed: (title) => `Join: ${title}`, services: { meet: "Google Meet", teams: "Microsoft Teams", zoom: "Zoom", jitsi: "Jitsi" }, noMeeting: "No event with a video link is on right now.",
  palette: "Search and commands", palettePlaceholder: "Search, or add: Dentist tomorrow 3pm", nothingFound: "Nothing found.", commands: "Commands", toggleSidebar: "Show or hide the sidebar",
  settings: "Settings", close: "Close", appearance: "Appearance", themes: { light: "Light", dark: "Dark", system: "System" },
  defaultReminder: "Reminder for new events", defaultReminderText: "For events with a time.",
  notifications: "Notifications", notificationsText: "This computer shows reminders.", background: "Keep running in the background", backgroundText: "Reminds you while the window is closed. Ctrl Q quits the app.",
  previewSetting: "Preview", previewText: "Show details when the mouse rests on an event.",
  openApp: "Open calendar", quit: "Quit", stillRunning: "The calendar keeps running and reminds you. Ctrl Q quits it.", notQuit: "Some changes would be lost. Please keep the app open.",
  two: "2 weeks", agenda: "Agenda", days: (n) => (n === 1 ? "1 day" : `${n} days`), weekends: "Weekends", weekendsText: "Show Saturday and Sunday in week and month.", hideWeekends: "Hide weekends", showWeekends: "Show weekends",
  noEvents: "No events in this time.", moreDays: "Load more days", untilDate: (day) => `until ${day}`,
  zone: "Time zone", searchZone: "Search for a city or time zone", zones: "More time zones", zonesText: "Stand to the left of your own time.", addZone: "Add time zone", removeZone: (city) => `Remove ${city}`, elsewhere: (time, city) => `In ${city}: ${time}`,
  calendarReminders: "Reminder for new events", withTime: "With a time", asInSettings: "As in the settings", allDayReminder: "Reminder for all-day events", allDayReminderText: "Single calendars can differ.",
  sets: "Sets", setsText: "The key with the number shows only these calendars, 0 shows all.", set: (n) => `Set ${n}`, all: "All", allCalendars: "All calendars", emptySet: (n) => `Set ${n} has no calendar yet. You assign them when you edit a calendar.`,
  tasks: "Tasks", closeTasks: "Close tasks", toggleTasks: "Show or hide tasks", addTask: "Add a task", addTaskHint: "For example: Report by Friday 2h", addAsTask: "Add as a task", addHeading: "Add", editTask: "Edit task",
  noTasks: "No tasks yet. Drag a task into the calendar to set time aside for it.", taskGroups: { overdue: "Overdue", today: "Today", later: "Upcoming", someday: "No date", done: "Done" }, doneTasks: (n) => `Done (${n})`,
  due: "Due", addDue: "Add a date", removeDue: "Remove the date", dueOn: (day) => `Due ${day}`, length: "Length", duration: (n) => (n < 60 ? `${n} min` : `${Math.floor(n / 60)} h${n % 60 ? ` ${n % 60} min` : ""}`), markDone: (title) => `${title} done`,
  finish: "Mark as done", reopen: "Reopen", unplan: "Take off the calendar", planned: "Task planned", unplanned: "Task taken off the calendar", taskIsDone: "Task done", taskCreated: "Task created", taskChanged: "Task changed", taskDeleted: "Task deleted",
  actions: "Actions", deleteKey: "Del", calendarColor: "Colour of the calendar", showAs: "Show as", busy: "Busy", free: "Free", visibility: "Visibility", normal: "Normal", private: "Private", task: "Task", taskDone: "Done task",
  edit: "Edit", duplicate: "Duplicate", copy: "Copy", paste: "Paste", copied: "Event copied", makeFree: "Show as free", makeBusy: "Show as busy", makePrivate: "Mark as private", makeNormal: "No longer private",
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
