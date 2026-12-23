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
        "Termine mit Gästen kannst du sehen und kopieren, aber noch nicht ändern",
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
        "Events with guests can be seen and copied, but not changed yet",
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
  entry("nextcloud", "Nextcloud", "Nextcloud", "calendars", false, {
    de: {
      summary: "Kalender auf deinem eigenen Server.",
      description: "Verbindet die Kalender deiner Nextcloud über den offenen Standard CalDAV.",
      features: ["Termine anlegen, ändern und löschen", "Eigene Serveradresse", "Geteilte Kalender"],
    },
    en: {
      summary: "Calendars on your own server.",
      description: "Connects the calendars of your Nextcloud through the open standard CalDAV.",
      features: ["Create, change and delete events", "Your own server address", "Shared calendars"],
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
