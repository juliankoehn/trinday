import type { Failure } from "../api"
import type { Call } from "../calls"
import type { Booking, BookingCommand, Offer, Schedule, Setup } from "./api"

export type Role = "admin" | "member"
export type Team = { id: string; name: string; role: Role }
export type Member = { id: string; name: string; email: string | null; role: Role; you: boolean }
export type Invited = { id: string; email: string; role: Role; expires: string; undelivered: boolean }
/** `key` is the secret of the invitation that was just made. */
export type TeamView = Team & { members: Member[]; invitations: Invited[]; key?: string }
export type TeamCommand =
  | { action: "rename" | "callMe"; name: string }
  | { action: "invite"; email: string; role: Role; lang: string }
  | { action: "setRole"; id: string; role: Role }
  | { action: "withdraw"; id: string }
  | { action: "remove"; id: string; open: Settle[] }
  | { action: "leave"; open: Settle[] }

/** What happens to a booking of someone who goes. Without `to` it goes to whoever's turn it is. */
export type Settle = { action: "handOver"; id: string; to?: string } | { action: "cancel"; id: string } | { action: "goOn"; /** The others who are there do it alone. */ id: string }
/** Who could take over a booking. */
export type Takers = { id: string; /** Everyone who is free then. Only administrators learn it. */ people: { id: string; name: string }[]; /** Someone who takes part in the booking type is free. */ someone: boolean; /** The event was changed by hand, so it stays where it is. */ fixed: boolean; /** The others who are there can do it alone. */ goesOn: boolean }

export type Priority = "high" | "normal" | "low"
/** `share` is in percent. */
export type Turn = { id: string; priority: Priority; share: number; /** Is there every time instead of taking turns. */ always?: boolean }
/** Who takes the bookings of an offer, and by what rules. With `everyone`, `hosts` only has those who differ from the usual. */
export type Who = { everyone: boolean; hosts: Turn[]; counted: "offer" | "team"; period: "recent" | "month" | "all"; moving: "keep" | "always" | "anew"; /** Hours of the team instead of those of each person. */ scheduleId: string | null }
export type Problem = "hours" | "calendar" | "signIn"
export type Colleague = { id: string; name: string; you: boolean; /** Why nobody can book them. Only administrators know it of others. */ problems: Problem[]; calls: Call[] }
export type Shared = { offer: Omit<Offer, "who">; who: Who }
/** What the user lets the team use. */
export type Chosen = { scheduleId: string | null; calendarId: string | null }
export type TeamSetup = { site: string; mail: boolean; team: Team; page: { handle: string; lang: string } | null; schedules: Schedule[]; offers: Shared[]; people: Colleague[]; seat: Chosen; bookings: Booking[]; /** Nobody new can book, because the team has no plan. */ paused?: boolean; /** When that will be so. */ until?: string | null }
export type TeamBookingCommand =
  | { action: "savePage"; page: { handle: string; lang: string } }
  | { action: "saveOffer"; shared: Shared; was?: Shared }
  | ({ action: "sit" } & Chosen)
  | Exclude<BookingCommand, { action: "savePage" | "saveOffer" }>

/** Of an offer that leaves it to each person. */
export const NOBODYS = "00000000-0000-0000-0000-000000000000"
const usual = (id: string): Turn => ({ id, priority: "normal", share: 100 })
export const turnOf = (who: Who, id: string) => who.hosts.find((one) => one.id === id) ?? (who.everyone ? usual(id) : undefined)
export const isUsual = ({ priority, share, always }: Turn) => priority === "normal" && share === 100 && !always
export const newWho = (people: Colleague[]): Who => ({ everyone: false, hosts: people.map(({ id }) => usual(id)), counted: "offer", period: "recent", moving: "keep", scheduleId: null })

/** With one turn changed, or without that person. */
export function withTurn(who: Who, id: string, change?: Partial<Turn>): Who {
  if (!change) return { ...who, hosts: who.hosts.filter((one) => one.id !== id) }
  const next = { ...(turnOf(who, id) ?? usual(id)), ...change }
  const others = who.hosts.filter((one) => one.id !== id)
  if (who.everyone && isUsual(next)) return { ...who, hosts: others }
  return { ...who, hosts: who.hosts.some((one) => one.id === id) ? who.hosts.map((one) => (one.id === id ? next : one)) : [...others, next] }
}
/** Nobody gains or loses anything by it. */
export const forEveryone = (who: Who, people: Colleague[], everyone: boolean): Who =>
  everyone ? { ...who, everyone, hosts: who.hosts.filter((one) => !isUsual(one)) } : { ...who, everyone, hosts: people.map(({ id }) => turnOf(who, id) ?? usual(id)) }

export const sharedOf = ({ who, ...offer }: Offer): Shared => ({ offer, who: who! })
/** The same pages edit what a team offers and what someone offers alone. */
export const setupOf = (team: TeamSetup): Setup & { team: TeamSetup } => ({
  site: team.site, mail: team.mail, teams: true, email: null, schedules: team.schedules, bookings: team.bookings, team,
  page: team.page && { ...team.page, name: team.team.name, ignored: [], notify: true },
  offers: team.offers.map(({ offer, who }) => ({ ...offer, who })),
})
export function teamCommand(command: BookingCommand, { people }: TeamSetup): TeamBookingCommand {
  if (command.action === "savePage") return { action: "savePage", page: { handle: command.page.handle, lang: command.page.lang } }
  if (command.action !== "saveOffer") return command
  const shared = sharedOf(command.offer)
  // Someone who left would be refused.
  const hosts = shared.who.hosts.filter((one) => people.some(({ id }) => id === one.id))
  return { action: "saveOffer", shared: { ...shared, who: { ...shared.who, hosts } }, ...(command.was && { was: sharedOf(command.was) }) }
}

/** Where the link of an invitation leads. What follows the # never reaches a server by itself. */
export const invitationLink = (site: string, key: string) => `${site || location.origin}/join#${key}`
const KEPT = "join"
/** Keeps an invitation while its owner signs in, which leads away from the page. */
export function keepInvitation() {
  if (location.pathname !== "/join") return
  if (location.hash.length > 1) sessionStorage.setItem(KEPT, location.hash.slice(1))
  history.replaceState(null, "", "/bookings")
}
export const keptInvitation = () => sessionStorage.getItem(KEPT) ?? undefined
export const dropInvitation = () => sessionStorage.removeItem(KEPT)

export type Manage = (command: TeamCommand) => Promise<TeamView | Failure>
