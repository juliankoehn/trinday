import { t } from "./i18n"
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

const entry = (id: BrandName & keyof typeof t.catalog, name: string, maker: string, category: Integration["category"], available: boolean): Integration =>
  ({ id, name, maker, category, available, steps: [], access: [], ...t.catalog[id] })

export const CATALOG: Integration[] = [
  entry("icloud", "iCloud", "Apple", "calendars", true),
  entry("googleCalendar", "Google Calendar", "Google", "calendars", false),
  entry("microsoft365", "Microsoft 365", "Microsoft", "calendars", false),
  entry("nextcloud", "Nextcloud", "Nextcloud", "calendars", true),
  entry("caldav", "CalDAV", "IETF", "calendars", true),
  entry("googleMeet", "Google Meet", "Google", "meetings", false),
  entry("teams", "Microsoft Teams", "Microsoft", "meetings", false),
  entry("zoom", "Zoom", "Zoom", "meetings", false),
  entry("jitsi", "Jitsi Meet", "Jitsi", "meetings", false),
]

export const nameOf = (id: string) => CATALOG.find((one) => one.id === id)?.name ?? id
