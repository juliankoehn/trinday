import { t } from "./i18n"
import type { BrandName } from "./parts/brands"

/** Pure data, so entries can come from elsewhere one day. */
export type Integration = {
  /** For calendar accounts the name of the provider at the server. */
  id: BrandName
  name: string
  /** Missing for what many make. */
  maker?: string
  /** Accounts for calendars are connected here. Video calls need nothing of their own. */
  category: "calendars" | "meetings" | "assistants"
  /** The account whose calendars bring this. */
  via?: BrandName
  /** One line for the overview. */
  summary: string
  description: string
  /** How to set it up. */
  steps: string[]
  features: string[]
  /** What it can access and what happens with it. */
  access: string[]
}

const entry = (id: BrandName & keyof typeof t.catalog, name: string, maker: string | undefined, category: Integration["category"], via?: BrandName): Integration =>
  ({ id, name, maker, category, via, steps: [], access: [], ...t.catalog[id] })

export const CATALOG: Integration[] = [
  entry("icloud", "iCloud", "Apple", "calendars"),
  entry("googleCalendar", "Google Calendar", "Google", "calendars"),
  entry("microsoft365", "Microsoft 365", "Microsoft", "calendars"),
  entry("nextcloud", "Nextcloud", "Nextcloud", "calendars"),
  entry("caldav", "CalDAV", "IETF", "calendars"),
  entry("googleMeet", "Google Meet", "Google", "meetings", "googleCalendar"),
  entry("teams", "Microsoft Teams", "Microsoft", "meetings", "microsoft365"),
  entry("zoom", "Zoom", "Zoom", "meetings"),
  entry("jitsi", "Jitsi Meet", "Jitsi", "meetings"),
  entry("assistants", t.assistantsName, undefined, "assistants"),
]

export const nameOf = (id: string) => CATALOG.find((one) => one.id === id)?.name ?? id
