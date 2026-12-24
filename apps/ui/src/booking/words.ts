import { format, lang } from "../i18n"

const many = (n: number, one: string, more: string) => `${n} ${n === 1 ? one : more}`

const de = {
  area: "Buchungen",
  tabs: { offers: "Buchungsarten", list: "Termine", hours: "Verfügbarkeit", page: "Buchungsseite" },
  offline: "Buchungen lassen sich nur mit Verbindung zum Server bearbeiten.", failed: "Das hat nicht geklappt. Bitte versuch es noch einmal.", loading: "Lädt …",
  start: "Lass andere freie Zeiten buchen", startText: "Du bekommst eine eigene Seite. Dort sehen andere nur, wann du frei bist, nie deine Termine. Wähl eine Adresse, alles Weitere kannst du später ändern.", startButton: "Seite anlegen",
  pageName: "Dein Name", pageNameText: "So sehen dich andere auf der Seite.", handle: "Adresse", handleText: "Kleinbuchstaben, Ziffern und Bindestriche, mindestens 3 Zeichen.", handleTaken: "Diese Adresse ist schon vergeben.", handleWrong: "Bitte nur Kleinbuchstaben, Ziffern und einzelne Bindestriche, mindestens 3 Zeichen.",
  handleChanged: "Links mit der alten Adresse funktionieren nach dem Speichern nicht mehr.",
  busyCalendars: "Diese Kalender machen dich belegt", busyText: "Einträge in Kalendern ohne Haken blockieren keine Zeiten. Buchungen zählen immer.",
  copyLink: "Link kopieren", copied: "Link kopiert", notCopied: "Der Link konnte nicht kopiert werden.", openPage: "Seite ansehen", saved: "Gespeichert", notExported: "Deine Buchungen fehlen, weil der Server nicht erreichbar ist.",
  newOffer: "Neue Buchungsart", offersText: "Jede Buchungsart hat eine eigene Dauer, eigene Regeln und einen eigenen Link.", noOffers: "Noch keine Buchungsart. Ohne eine kann niemand buchen.", firstOffer: "Kennenlernen",
  title: "Titel", slug: "Link", slugTaken: "Diesen Link hat schon eine andere Buchungsart.", slugWrong: "Bitte nur Kleinbuchstaben, Ziffern und einzelne Bindestriche.", titleMissing: "Bitte gib einen Titel ein.",
  description: "Beschreibung", place: "Ort", placeHint: "Adresse oder Link zum Videoanruf", placeText: "Einen Link sehen Gäste erst, wenn sie gebucht haben.",
  duration: "Dauer in Minuten", schedule: "Verfügbarkeit", calendar: "Eintragen in", noCalendar: "Kalender wählen", needsCalendar: "Der Kalender fehlt oder lässt sich nicht ändern. So lange kann niemand buchen.",
  confirm: "Ich bestätige jede Anfrage", confirmText: "Bis dahin bleibt die Zeit für den Gast reserviert.", active: "Aktiv", activeName: (title: string) => `${title} ist buchbar`, hidden: "aus",
  rules: "Regeln", before: "Puffer davor", after: "Puffer danach", notice: "Vorlauf", noticeText: "So kurzfristig darf höchstens gebucht werden.", ahead: "Tage im Voraus", step: "Beginn alle", perDay: "Höchstens pro Tag", noLimit: "Ohne Grenze", none: "Keiner",
  minutes: (n: number) => (n % 1440 === 0 && n ? many(n / 1440, "Tag", "Tage") : n % 60 === 0 && n ? many(n / 60, "Stunde", "Stunden") : `${n} Minuten`),
  back: "Zurück", save: "Speichern", cancel: "Abbrechen", remove: "Löschen", edit: "Bearbeiten",
  deleteOffer: "Buchungsart löschen?", deleteOfferText: (title: string) => `Über den Link zu „${title}“ kann danach niemand mehr buchen. Gebuchte Termine bleiben bestehen.`,
  deleteSchedule: "Verfügbarkeit löschen?", deleteScheduleText: (name: string) => `„${name}“ wird endgültig gelöscht.`, scheduleUsed: "Diese Verfügbarkeit gehört noch zu einer Buchungsart.",
  hoursText: "Zu diesen Zeiten bist du buchbar, solange kein Termin dazwischenliegt.", newSchedule: "Neue Verfügbarkeit", workHours: "Arbeitszeit", scheduleName: "Name", zone: "Zeitzone", nameMissing: "Bitte gib einen Namen ein.",
  off: "Nicht buchbar", addTime: (day: string) => `Zeit hinzufügen: ${day}`, removeTime: (day: string, n: number) => `Zeit ${n} entfernen: ${day}`, from: (day: string, n: number) => `${day}, Zeit ${n}, von`, until: (day: string, n: number) => `${day}, Zeit ${n}, bis`,
  wrongTime: "Bei mindestens einer Zeit liegt das Ende nicht nach dem Beginn.",
  exceptions: "Ausnahmen", exceptionsText: "Andere Zeiten für einzelne Tage, zum Beispiel an Urlaubstagen.", exceptionDay: "Tag", addException: "Ausnahme hinzufügen", removeException: (day: string) => `Ausnahme entfernen: ${day}`,
  requests: "Anfragen", upcoming: "Kommende", past: "Vergangene und abgesagte", nothing: "Noch keine Buchungen. Teile den Link zu deiner Seite, dann erscheinen sie hier.",
  accept: "Zusagen", decline: "Ablehnen", cancelBooking: "Absagen",
  declineTitle: "Anfrage ablehnen?", cancelTitle: "Termin absagen?", tellText: (email: string) => `Dieser Server verschickt keine E-Mails. Der Gast sieht es nur auf der Seite der Buchung. Schreib am besten auch an ${email}.`, tellByMail: (email: string) => `${email} bekommt eine E-Mail.`, reason: "Grund (sichtbar für den Gast)",
  status: { pending: "Wartet auf Bestätigung", accepted: "Bestätigt", declined: "Abgelehnt", cancelled: "Abgesagt" },
  outdated: "Die Buchung hat sich inzwischen geändert.", lockedEvent: "Der Termin lässt sich hier nicht ändern.", waitingCount: (n: number) => many(n, "offene Anfrage", "offene Anfragen"),
  // For visitors
  bookWith: (name: string) => `Termin mit ${name}`, choose: "Was möchtest du buchen?", notFound: "Diese Seite gibt es nicht", notFoundText: "Vielleicht ist der Link veraltet oder unvollständig.", nobody: "Hier lässt sich gerade nichts buchen.",
  online: "Online, der Link folgt nach der Buchung", needsYes: (name: string) => `${name} bestätigt jede Anfrage`, pickDay: "Tag wählen", noneInMonth: "In diesem Monat ist nichts mehr frei.", nextMonth: "Nächster Monat", pickHint: "Wähl einen Tag mit freien Zeiten.",
  yourName: "Name", yourEmail: "E-Mail", message: "Nachricht (optional)", book: "Buchen", ask: "Anfragen", booking: "Wird gebucht …", emailWrong: "Bitte prüfe die E-Mail-Adresse.",
  taken: "Diese Zeit ist inzwischen vergeben. Bitte wähl eine andere.", tooMany: "Zu viele Versuche. Bitte warte ein paar Minuten.", unreachable: "Der Server ist gerade nicht erreichbar.", retry: "Erneut versuchen",
  done: "Dein Termin ist gebucht", asked: "Deine Anfrage ist gesendet", askedText: (name: string) => `${name} muss noch zusagen. Den Stand siehst du auf dieser Seite.`, askedMail: (name: string) => `${name} muss noch zusagen. Du bekommst dann eine E-Mail.`, wasDeclined: "Die Anfrage wurde abgelehnt", wasCancelled: "Der Termin ist abgesagt", over: "Der Termin ist vorbei",
  keep: "Speichere diese Seite. Nur hier kannst du verschieben oder absagen.", keepMail: (email: string) => `Eine E-Mail an ${email} ist unterwegs. Darin steht auch der Link zu dieser Seite, auf der du verschieben oder absagen kannst.`,
  noAnswer: "Der Server hat nicht geantwortet. Versuch es noch einmal, gebucht wird trotzdem nur einmal.", checkInput: "Bitte prüfe deine Angaben.", changedMeanwhile: "Die Buchung hat sich inzwischen geändert.", askHost: (name: string) => `Das geht hier nicht mehr. Bitte wende dich direkt an ${name}.`,
  moveQuestion: "Termin verschieben?", moveNeedsYes: (name: string) => `${name} muss der neuen Zeit zustimmen.`,
  discardTitle: "Änderungen verwerfen?", discardText: "Deine Änderungen sind noch nicht gespeichert.", discard: "Verwerfen",
  undelivered: "E-Mails an diese Adresse kommen nicht an.", answers: { accepted: "Der Gast hat zugesagt", tentative: "Der Gast hat mit Vielleicht geantwortet" }, wrote: "Antwort vom Gast",
  notify: "E-Mail, wenn Gäste etwas tun", notifyText: (email: string) => `Bei Buchungen, Anfragen, Absagen und Antworten, an ${email}.`, notifyUnknown: "Dafür fehlt uns deine Adresse. Melde dich einmal im Browser an, dann kennen wir sie.", linkTitle: "Dein Link zur Buchung", file: "In den Kalender", move: "Verschieben", moveHere: "Hierher verschieben", moveTitle: "Neue Zeit wählen", keepTime: "Zeit behalten", again: "Neuen Termin buchen", cancelText: "Die Zeit wird wieder frei.", privacy: (name: string) => `Name, E-Mail und Nachricht gehen an ${name}.`,
}
const en: typeof de = {
  area: "Bookings",
  tabs: { offers: "Booking types", list: "Bookings", hours: "Availability", page: "Booking page" },
  offline: "Bookings can only be edited while the server can be reached.", failed: "That did not work. Please try again.", loading: "Loading …",
  start: "Let others book your free time", startText: "You get a page of your own. Others only see when you are free, never your events. Choose an address, you can change everything else later.", startButton: "Create page",
  pageName: "Your name", pageNameText: "This is how others see you on the page.", handle: "Address", handleText: "Lower-case letters, digits and hyphens, at least 3 characters.", handleTaken: "This address is taken.", handleWrong: "Only lower-case letters, digits and single hyphens, at least 3 characters.",
  handleChanged: "Links with the old address stop working once you save.",
  busyCalendars: "These calendars make you busy", busyText: "Entries in unchecked calendars do not block any time. Bookings always count.",
  copyLink: "Copy link", copied: "Link copied", notCopied: "The link could not be copied.", openPage: "View page", saved: "Saved", notExported: "Your bookings are missing because the server cannot be reached.",
  newOffer: "New booking type", offersText: "Every booking type has its own length, rules and link.", noOffers: "No booking type yet. Nobody can book without one.", firstOffer: "Intro call",
  title: "Title", slug: "Link", slugTaken: "Another booking type has this link.", slugWrong: "Only lower-case letters, digits and single hyphens.", titleMissing: "Please enter a title.",
  description: "Description", place: "Place", placeHint: "Address or link to a video call", placeText: "Guests only see a link once they have booked.",
  duration: "Length in minutes", schedule: "Availability", calendar: "Add to", noCalendar: "Choose a calendar", needsCalendar: "The calendar is missing or cannot be changed. Nobody can book until then.",
  confirm: "I confirm every request", confirmText: "Until then the time stays reserved for the guest.", active: "Active", activeName: (title) => `${title} can be booked`, hidden: "off",
  rules: "Rules", before: "Buffer before", after: "Buffer after", notice: "Notice", noticeText: "The shortest notice someone can book at.", ahead: "Days ahead", step: "Starts every", perDay: "At most per day", noLimit: "No limit", none: "None",
  minutes: (n) => (n % 1440 === 0 && n ? many(n / 1440, "day", "days") : n % 60 === 0 && n ? many(n / 60, "hour", "hours") : `${n} minutes`),
  back: "Back", save: "Save", cancel: "Cancel", remove: "Delete", edit: "Edit",
  deleteOffer: "Delete booking type?", deleteOfferText: (title) => `Nobody can book through the link to “${title}” any more. Existing bookings stay.`,
  deleteSchedule: "Delete availability?", deleteScheduleText: (name) => `“${name}” will be deleted for good.`, scheduleUsed: "A booking type still uses this availability.",
  hoursText: "You can be booked at these times unless an event is in the way.", newSchedule: "New availability", workHours: "Working hours", scheduleName: "Name", zone: "Time zone", nameMissing: "Please enter a name.",
  off: "Not bookable", addTime: (day) => `Add time: ${day}`, removeTime: (day, n) => `Remove time ${n}: ${day}`, from: (day, n) => `${day}, time ${n}, from`, until: (day, n) => `${day}, time ${n}, until`,
  wrongTime: "At least one time does not end after it starts.",
  exceptions: "Exceptions", exceptionsText: "Other times for single days, such as holidays.", exceptionDay: "Day", addException: "Add exception", removeException: (day) => `Remove exception: ${day}`,
  requests: "Requests", upcoming: "Upcoming", past: "Past and cancelled", nothing: "No bookings yet. Share the link to your page and they will show up here.",
  accept: "Accept", decline: "Decline", cancelBooking: "Cancel booking",
  declineTitle: "Decline this request?", cancelTitle: "Cancel this booking?", tellText: (email) => `This server does not send emails. The guest only sees this on the page of the booking, so please also write to ${email}.`, tellByMail: (email) => `${email} gets an email.`, reason: "Reason (the guest sees it)",
  status: { pending: "Waits for confirmation", accepted: "Confirmed", declined: "Declined", cancelled: "Cancelled" },
  outdated: "The booking has changed meanwhile.", lockedEvent: "The event cannot be changed here.", waitingCount: (n) => many(n, "open request", "open requests"),
  bookWith: (name) => `Meet ${name}`, choose: "What would you like to book?", notFound: "This page does not exist", notFoundText: "The link may be outdated or incomplete.", nobody: "Nothing can be booked here right now.",
  online: "Online, you get the link after booking", needsYes: (name) => `${name} confirms every request`, pickDay: "Choose a day", noneInMonth: "Nothing is free this month any more.", nextMonth: "Next month", pickHint: "Choose a day with free times.",
  yourName: "Name", yourEmail: "Email", message: "Message (optional)", book: "Book", ask: "Send request", booking: "Booking …", emailWrong: "Please check the email address.",
  taken: "This time has just been taken. Please choose another one.", tooMany: "Too many attempts. Please wait a few minutes.", unreachable: "The server cannot be reached right now.", retry: "Try again",
  done: "You are booked", asked: "Your request is sent", askedText: (name) => `${name} still has to accept. This page shows the current state.`, askedMail: (name) => `${name} still has to accept. You will get an email then.`, wasDeclined: "The request was declined", wasCancelled: "The booking is cancelled", over: "The booking is over",
  keep: "Save this page. It is the only place where you can move or cancel the booking.", keepMail: (email) => `An email to ${email} is on its way. It also has the link to this page, where you can move or cancel the booking.`,
  noAnswer: "The server did not answer. Try again, you will still be booked only once.", checkInput: "Please check what you entered.", changedMeanwhile: "The booking has changed meanwhile.", askHost: (name) => `This is no longer possible here. Please contact ${name} directly.`,
  moveQuestion: "Move the booking?", moveNeedsYes: (name) => `${name} has to agree to the new time.`,
  discardTitle: "Discard changes?", discardText: "Your changes are not saved yet.", discard: "Discard",
  undelivered: "Emails to this address do not arrive.", answers: { accepted: "The guest accepted", tentative: "The guest answered with maybe" }, wrote: "Answer from the guest",
  notify: "Email when guests do something", notifyText: (email) => `About bookings, requests, cancellations and answers, to ${email}.`, notifyUnknown: "We do not know your address yet. Sign in once in the browser and we will.", linkTitle: "Your link to the booking", file: "Add to calendar", move: "Reschedule", moveHere: "Move to this time", moveTitle: "Choose a new time", keepTime: "Keep the time", again: "Book again", cancelText: "The time becomes free again.", privacy: (name) => `Your name, email and message go to ${name}.`,
}
export const w = lang === "de" ? de : en

/** A UTC time as a clock in `tz` shows it, like 2026-12-24T09:00. */
export const inTz = (utc: string, tz: string) => new Date(utc).toLocaleString("sv", { timeZone: tz }).slice(0, 16).replace(" ", "T")
export const longDay = (local: string) => format(local.slice(0, 10), { weekday: "long", day: "numeric", month: "long", year: "numeric" })

export async function copyLink(url: string, onMessage: (text: string) => void) {
  onMessage(await navigator.clipboard.writeText(url).then(() => w.copied, () => w.notCopied))
}
