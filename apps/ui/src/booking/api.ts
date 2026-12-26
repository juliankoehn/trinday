import type { Brand } from "../book/Card"
import type { Call } from "../calls"
import type { TeamSetup, Who } from "./team"

/** From and until, in minutes since midnight. A day ends at 1440. */
export type Hours = [number, number]
export type Schedule = { id: string; name: string; tz: string; /** The address the user sets out from. */ home: string; /** Starts with Monday. */ weekly: Hours[][]; /** Replaces the hours of single days. Without any the day is off. */ days: Record<string, Hours[]> }
/** `phone` and `guest` are filled in by the visitor, and calls get their link later, so they have no text here. */
export type PlaceKind = "address" | "online" | Call | "phone" | "guest"
export type Place = { id: string; kind: PlaceKind; text: string }
export type QuestionKind = "short" | "long" | "number" | "phone" | "date" | "one" | "many" | "check"
export type Question = { id: string; label: string; hint: string; kind: QuestionKind; required: boolean; options: string[] }
export type Ask = "no" | "optional" | "required"
export type Offer = {
  id: string; slug: string; title: string; description: string; places: Place[]
  /** The usual length. */
  minutes: number
  /** All there are to pick from. Empty when there is only one. */
  lengths: number[]
  step: number; before: number; after: number
  /** The way there has to fit in too, and is at most this many minutes long. */
  travel?: { most: number } | null
  /** Minutes that have to be left until it starts. */
  notice: number
  /** Days. */
  ahead: number
  /** Days of the schedule, both included. */
  firstDay: string | null; lastDay: string | null
  perDay: number | null; perWeek: number | null; perGuest: number | null
  notes: Ask; questions: Question[]
  /** How many others the guest may bring. The server leaves out none. */
  companions?: number
  /** Can have {offer} and {name} in it. Empty for the usual one. */
  eventTitle: string
  thanks: string; redirect: string
  /** Minutes before it starts, when the guest gets a mail, and what else to say in it. The server leaves out what is empty. */
  reminders?: number[]; reminderText?: string
  confirm: boolean; active: boolean
  scheduleId: string; calendarId: string | null
  /** Only of a team. Each person then brings their own hours and calendar. */
  who?: Who
}
export type Page = { handle: string; name: string; ignored: string[]; /** Mail about what guests do, in this language. */ notify: boolean; lang: string }
export type Visitor = { name: string; email: string; notes: string; tz: string; lang?: string; /** Who comes along. */ companions?: Companion[] }
export type Companion = { name: string; email: string }
export type Status = "pending" | "accepted" | "declined" | "cancelled"
/** Times are UTC. */
export type Booking = { id: string; offerId: string | null; title: string; visitor: Visitor; status: Status; reason: string; start: string; end: string; eventId: string | null; /** Our mail does not arrive. */ undelivered: boolean; /** From their calendar. */ answer: "open" | "accepted" | "tentative" | "declined" | null; /** What they last wrote back. */ said: string; place: string; placeByGuest: boolean; answers: { question: string; answer: string }[]; /** Of those the guest brings, whoever got mail. */ companions?: { email: string; undelivered: boolean; answer: "open" | "accepted" | "tentative" | "declined" | null }[]; /** Of a booking that a team gave to someone. */ teamId?: string | null; hostId?: string; host?: string; /** Who has it now, when it moved on to someone else of the team. */ passedTo?: string; /** Follows the booking of someone else, who answers for all. */ leadId?: string | null; /** Who else is there, whoever leads first. */ mates?: Mate[] }
/** Someone at the same appointment, with the booking they have for it. */
export type Mate = { id: string; hostId: string; host: string }
export type Setup = { /** Where the public pages are, without a slash at the end. Empty during development. */ site: string; page: Page | null; schedules: Schedule[]; offers: Offer[]; bookings: Booking[]; /** Whether mail is sent, and where the user gets it. */ mail: boolean; email: string | null; /** Whether this server has teams. */ teams?: boolean; /** Only while it is the one of a team. */ team?: TeamSetup }

export type BookingCommand =
  | { action: "savePage"; page: Page; /** Both are for the first schedule, which a new page gets. */ tz: string; hours: string }
  | { action: "saveSchedule"; schedule: Schedule }
  | { action: "saveOffer"; offer: Offer; /** Fails with `refused` when it is no longer like this. */ was?: Offer }
  | { action: "deleteSchedule" | "deleteOffer" | "accept"; id: string }
  | { action: "decline" | "cancel"; id: string; reason: string }
  | { action: "handOver"; /** Only of a team. */ id: string; to: string }

/** What visitors get to see. */
export type Shown = { slug: string; title: string; description: string; /** An online one has no text, because only those who booked get the link. */ places: Place[]; minutes: number; lengths: number[]; confirm: boolean; notes: Ask; questions: Question[]; companions?: number; /** The times depend on the place, so it is asked for first. */ travel?: boolean }
/** What a visitor picked and filled in. A question that is agreed to has the answer "✓". */
export type Choices = { minutes?: number; place?: string; detail?: string; answers: Record<string, string[]>; companions?: Companion[] }
export type Ticket = { id: string; host: string; brand?: Brand; /** Who of the team it is with. */ with?: string | null; title: string; location: string; placeByGuest: boolean; /** Its link is still to come. */ call?: Call | null; start: string; end: string; status: Status; reason: string; visitor: Visitor; handle: string; slug: string | null; /** The host has to agree to another time. */ confirm: boolean; /** How many others the visitor may bring. */ companions: number; mail: boolean; thanks: string; redirect: string }
