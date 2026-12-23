import { lang } from "./i18n"
import type { BrandName } from "./parts/brands"

/** Pure data, so entries can come from elsewhere one day. What an available one needs to be set up is in `Integrations`. */
export type Integration = {
  /** For calendar accounts the name of the provider at the server. */
  id: BrandName
  name: string
  maker: string
  category: "calendars" | "meetings"
  available: boolean
  /** One line for the overview. */
  summary: string
  description: string
  /** How to set it up. */
  steps: string[]
  features: string[]
  /** What it can access and what happens with it. */
  access: string[]
}

type Text = Pick<Integration, "summary" | "description" | "features"> & Partial<Pick<Integration, "steps" | "access">>
const entry = (id: BrandName, name: string, maker: string, category: Integration["category"], available: boolean, texts: { de: Text; en: Text }): Integration =>
  ({ id, name, maker, category, available, steps: [], access: [], ...texts[lang] })

export const CATALOG: Integration[] = [
  entry("icloud", "iCloud", "Apple", "calendars", true, {
    de: {
      summary: "Kalender von iPhone, iPad und Mac, auch geteilte.",
      description: "Zeigt deine iCloud-Kalender hier an und gleicht Änderungen in beide Richtungen ab, auch im geteilten Familienkalender.",
      steps: [
        "Melde dich auf account.apple.com an und öffne „Anmeldung und Sicherheit“.",
        "Erstell unter „App-spezifische Passwörter“ ein neues Passwort, zum Beispiel mit dem Namen „Kalender“.",
        "Gib es hier zusammen mit deiner Apple-Account-Adresse ein.",
      ],
      features: [
        "Termine anlegen, ändern, verschieben und löschen",
        "Geteilte Kalender, bei Schreibrecht auch zum Ändern",
        "Teilnehmer einladen und auf Einladungen antworten",
      ],
      access: [
        "Die App liest und ändert die Kalender deines Accounts. Mails, Fotos und Dateien nutzt sie nicht.",
        "Das Passwort liegt verschlüsselt auf dem Server. Du kannst es bei Apple jederzeit widerrufen.",
        "Trennst du das Konto, verschwinden Passwort und Termine hier. Bei iCloud bleibt alles erhalten.",
      ],
    },
    en: {
      summary: "Calendars of iPhone, iPad and Mac, shared ones too.",
      description: "Shows your iCloud calendars here and keeps changes the same on both sides, also in the shared family calendar.",
      steps: [
        "Sign in at account.apple.com and open “Sign-In and Security”.",
        "Create a new password under “App-Specific Passwords”, for example with the name “Calendar”.",
        "Enter it here together with the address of your Apple Account.",
      ],
      features: [
        "Create, change, move and delete events",
        "Shared calendars, with changes where you may write",
        "Invite guests and answer invitations",
      ],
      access: [
        "The app reads and changes the calendars of your account. It does not use mail, photos or files.",
        "The password is stored encrypted on the server. You can revoke it at Apple at any time.",
        "When you disconnect the account, password and events disappear here. Everything stays at iCloud.",
      ],
    },
  }),
  entry("googleCalendar", "Google Calendar", "Google", "calendars", false, {
    de: {
      summary: "Private Konten und Google Workspace.",
      description: "Bringt deine Google-Kalender hierher und gleicht Änderungen in beide Richtungen ab.",
      features: ["Termine anlegen, ändern und löschen", "Anmeldung direkt bei Google, ohne Passwort in der App", "Meet-Link beim Anlegen eines Termins"],
    },
    en: {
      summary: "Personal accounts and Google Workspace.",
      description: "Brings your Google calendars here and keeps changes the same on both sides.",
      features: ["Create, change and delete events", "Sign in directly at Google, without a password in the app", "A Meet link when you create an event"],
    },
  }),
  entry("microsoft365", "Microsoft 365", "Microsoft", "calendars", false, {
    de: {
      summary: "Outlook-Kalender aus Beruf und Privatleben.",
      description: "Bringt deine Outlook-Kalender hierher und gleicht Änderungen in beide Richtungen ab.",
      features: ["Termine anlegen, ändern und löschen", "Anmeldung direkt bei Microsoft, ohne Passwort in der App", "Teams-Link beim Anlegen eines Termins"],
    },
    en: {
      summary: "Outlook calendars from work and home.",
      description: "Brings your Outlook calendars here and keeps changes the same on both sides.",
      features: ["Create, change and delete events", "Sign in directly at Microsoft, without a password in the app", "A Teams link when you create an event"],
    },
  }),
  entry("nextcloud", "Nextcloud", "Nextcloud", "calendars", true, {
    de: {
      summary: "Kalender auf deinem eigenen Server.",
      description: "Zeigt die Kalender deiner Nextcloud hier an und gleicht Änderungen in beide Richtungen ab.",
      steps: [
        "Öffne in deiner Nextcloud die Einstellungen und dort „Sicherheit“.",
        "Erstell unten auf der Seite ein neues App-Passwort, zum Beispiel mit dem Namen „Kalender“.",
        "Gib es hier zusammen mit der Adresse deiner Nextcloud und dem angezeigten Benutzernamen ein.",
      ],
      features: ["Termine anlegen, ändern, verschieben und löschen", "Geteilte Kalender, bei Schreibrecht auch zum Ändern", "Teilnehmer einladen, wenn deine Nextcloud E-Mails verschickt"],
      access: [
        "Die App liest und ändert deine Kalender. Dateien, Kontakte und Nachrichten nutzt sie nicht.",
        "Das Passwort liegt verschlüsselt auf dem Server. Du kannst es in deiner Nextcloud jederzeit widerrufen.",
        "Deine Nextcloud muss aus dem Internet über https erreichbar sein.",
        "Trennst du das Konto, verschwinden Passwort und Termine hier. In deiner Nextcloud bleibt alles erhalten.",
      ],
    },
    en: {
      summary: "Calendars on your own server.",
      description: "Shows the calendars of your Nextcloud here and keeps changes the same on both sides.",
      steps: [
        "Open the settings of your Nextcloud and there “Security”.",
        "Create a new app password at the bottom of the page, for example with the name “Calendar”.",
        "Enter it here together with the address of your Nextcloud and the user name shown there.",
      ],
      features: ["Create, change, move and delete events", "Shared calendars, with changes where you may write", "Invite guests, if your Nextcloud sends emails"],
      access: [
        "The app reads and changes your calendars. It does not use files, contacts or messages.",
        "The password is stored encrypted on the server. You can revoke it in your Nextcloud at any time.",
        "Your Nextcloud has to be reachable from the internet with https.",
        "When you disconnect the account, password and events disappear here. Everything stays in your Nextcloud.",
      ],
    },
  }),
  entry("caldav", "CalDAV", "IETF", "calendars", true, {
    de: {
      summary: "Jeder andere Kalenderserver mit offenem Standard.",
      description: "Verbindet Kalender von Anbietern und eigenen Servern, die den offenen Standard CalDAV sprechen, zum Beispiel Fastmail, mailbox.org, Baïkal oder Radicale.",
      steps: [
        "Such in der Hilfe deines Anbieters nach der CalDAV-Adresse.",
        "Erstell ein App-Passwort, falls dein Anbieter das anbietet. Sonst nimm dein normales Passwort.",
        "Gib hier Adresse, Benutzername und Passwort ein. Bei Baïkal muss die Anmeldung dafür auf „Basic“ stehen.",
      ],
      features: ["Termine anlegen, ändern, verschieben und löschen", "Geteilte Kalender, bei Schreibrecht auch zum Ändern"],
      access: [
        "Die App liest und ändert die Kalender deines Kontos.",
        "Das Passwort liegt verschlüsselt auf dem Server und geht nur an die Adresse, die du eingibst.",
        "Der Server muss aus dem Internet über https erreichbar sein.",
        "Trennst du das Konto, verschwinden Passwort und Termine hier. Beim Anbieter bleibt alles erhalten.",
      ],
    },
    en: {
      summary: "Any other calendar server with the open standard.",
      description: "Connects calendars of providers and own servers that speak the open standard CalDAV, for example Fastmail, mailbox.org, Baïkal or Radicale.",
      steps: [
        "Look for the CalDAV address in the help of your provider.",
        "Create an app password if your provider offers that. Otherwise use your usual password.",
        "Enter address, user name and password here. Baïkal has to use the sign-in type “Basic” for this.",
      ],
      features: ["Create, change, move and delete events", "Shared calendars, with changes where you may write"],
      access: [
        "The app reads and changes the calendars of your account.",
        "The password is stored encrypted on the server and only goes to the address you enter.",
        "The server has to be reachable from the internet with https.",
        "When you disconnect the account, password and events disappear here. Everything stays at the provider.",
      ],
    },
  }),
  entry("googleMeet", "Google Meet", "Google", "meetings", false, {
    de: { summary: "Meet-Link direkt beim Anlegen.", description: "Erzeugt beim Anlegen eines Termins einen Meet-Link. Bestehende Meet-Links erkennt die App schon heute und zeigt „Beitreten“.", features: ["Link mit einem Klick am Termin", "Beitreten aus Termin und Erinnerung"] },
    en: { summary: "A Meet link as you create an event.", description: "Creates a Meet link together with an event. The app already recognises Meet links and offers to join.", features: ["A link with one click in the event", "Join from the event and its reminder"] },
  }),
  entry("teams", "Microsoft Teams", "Microsoft", "meetings", false, {
    de: { summary: "Teams-Besprechung direkt beim Anlegen.", description: "Erzeugt beim Anlegen eines Termins eine Teams-Besprechung. Bestehende Teams-Links erkennt die App schon heute und zeigt „Beitreten“.", features: ["Besprechung mit einem Klick am Termin", "Beitreten aus Termin und Erinnerung"] },
    en: { summary: "A Teams meeting as you create an event.", description: "Creates a Teams meeting together with an event. The app already recognises Teams links and offers to join.", features: ["A meeting with one click in the event", "Join from the event and its reminder"] },
  }),
  entry("zoom", "Zoom", "Zoom", "meetings", false, {
    de: { summary: "Zoom-Meeting direkt beim Anlegen.", description: "Erzeugt beim Anlegen eines Termins ein Zoom-Meeting. Bestehende Zoom-Links erkennt die App schon heute und zeigt „Beitreten“.", features: ["Meeting mit einem Klick am Termin", "Beitreten aus Termin und Erinnerung"] },
    en: { summary: "A Zoom meeting as you create an event.", description: "Creates a Zoom meeting together with an event. The app already recognises Zoom links and offers to join.", features: ["A meeting with one click in the event", "Join from the event and its reminder"] },
  }),
  entry("jitsi", "Jitsi Meet", "Jitsi", "meetings", false, {
    de: { summary: "Freie Videokonferenz ohne Konto.", description: "Erzeugt beim Anlegen eines Termins einen Jitsi-Raum. Links zu meet.jit.si erkennt die App schon heute und zeigt „Beitreten“.", features: ["Raum mit einem Klick am Termin", "Kein Konto nötig"] },
    en: { summary: "Free video calls without an account.", description: "Creates a Jitsi room together with an event. The app already recognises links to meet.jit.si and offers to join.", features: ["A room with one click in the event", "No account needed"] },
  }),
]

export const nameOf = (id: string) => CATALOG.find((one) => one.id === id)?.name ?? id
