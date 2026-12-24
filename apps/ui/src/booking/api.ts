/** From and until, in minutes since midnight. A day ends at 1440. */
export type Hours = [number, number]
export type Schedule = { id: string; name: string; tz: string; /** Starts with Monday. */ weekly: Hours[][]; /** Replaces the hours of single days. Without any the day is off. */ days: Record<string, Hours[]> }
export type Offer = {
  id: string; slug: string; title: string; description: string; location: string
  minutes: number; step: number; before: number; after: number
  /** Minutes that have to be left until it starts. */
  notice: number
  /** Days. */
  ahead: number
  perDay: number | null
  confirm: boolean; active: boolean
  scheduleId: string; calendarId: string | null
}
export type Page = { handle: string; name: string; ignored: string[]; /** Mail about what guests do, in this language. */ notify: boolean; lang: string }
export type Visitor = { name: string; email: string; notes: string; tz: string; lang?: string }
export type Status = "pending" | "accepted" | "declined" | "cancelled"
/** Times are UTC. */
export type Booking = { id: string; offerId: string | null; title: string; visitor: Visitor; status: Status; reason: string; start: string; end: string; eventId: string | null; /** Our mail does not arrive. */ undelivered: boolean; /** From their calendar. */ answer: "open" | "accepted" | "tentative" | "declined" | null; /** What they last wrote back. */ said: string }
export type Setup = { /** Where the public pages are, without a slash at the end. Empty during development. */ site: string; page: Page | null; schedules: Schedule[]; offers: Offer[]; bookings: Booking[]; /** Whether mail is sent, and where the user gets it. */ mail: boolean; email: string | null }

export type BookingCommand =
  | { action: "savePage"; page: Page; /** Both are for the first schedule, which a new page gets. */ tz: string; hours: string }
  | { action: "saveSchedule"; schedule: Schedule }
  | { action: "saveOffer"; offer: Offer }
  | { action: "deleteSchedule" | "deleteOffer" | "accept"; id: string }
  | { action: "decline" | "cancel"; id: string; reason: string }

/** What visitors get to see. */
export type Shown = { slug: string; title: string; description: string; location: string; online: boolean; minutes: number; confirm: boolean }
export type Ticket = { id: string; host: string; title: string; location: string; start: string; end: string; status: Status; reason: string; visitor: Visitor; handle: string; slug: string | null; /** The host has to agree to another time. */ confirm: boolean; mail: boolean }
