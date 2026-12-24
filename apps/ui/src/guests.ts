import type { Answer, CalendarEvent, Edit, Guest } from "./core"

export type Contact = { email: string; name: string }
export const nameOfGuest = ({ name, email }: Contact) => name || email

const PLAIN = `[^\\s"<>,;:\\\\@]+`
const EMAIL = new RegExp(`^${PLAIN}@${PLAIN}\\.${PLAIN}$`)

/** Reads `Kim <kim@example.com>, lou@example.com`. `rest` is what is no address. */
export function readGuests(text: string): { found: Contact[]; rest: string } {
  const found: Contact[] = []
  const rest: string[] = []
  for (const part of (text.match(/("[^"]*"|[^,;\n])+/g) ?? []).map((part) => part.trim()).filter(Boolean)) {
    const [, name = "", address = part] = part.match(/^(.*)<([^<>]+)>$/) ?? []
    const email = address.trim().toLowerCase()
    if (EMAIL.test(email) && email.length <= 254) found.push({ email, name: name.replaceAll('"', "").trim().slice(0, 200) })
    else rest.push(part)
  }
  return { found, rest: rest.join(", ") }
}

/** Everyone the user has met in an event, by name. */
export function contactsOf(events: Iterable<CalendarEvent>): Contact[] {
  const known = new Map<string, string>()
  const add = ({ email, name }: Contact) => void (known.get(email) || known.set(email, name))
  for (const event of events) {
    event.guests?.forEach(add)
    if (event.organizer) add(event.organizer)
  }
  return [...known].map(([email, name]) => ({ email, name })).sort((a, b) => nameOfGuest(a).localeCompare(nameOfGuest(b)))
}

/** Everyone invited to any date of these. */
export const invited = (...events: (CalendarEvent | Edit)[]) =>
  new Set(events.flatMap((event) => [event, ...("exceptions" in event ? event.exceptions.flatMap((e) => e.details ?? []) : [])]).flatMap((details) => (details.guests ?? []).map((guest) => guest.email))).size

/** Puts the user's own changes to the list on top of the list as it is now. */
export function mergeGuests(base: Guest[], mine: Guest[], theirs: Guest[]): Guest[] {
  const find = (guests: Guest[], { email }: Guest) => guests.find((guest) => guest.email === email)
  const kept = theirs.filter((guest) => !find(base, guest) || find(mine, guest)).map((guest) => {
    const [before, own] = [find(base, guest), find(mine, guest)]
    return own && own.optional !== before?.optional ? { ...guest, optional: own.optional } : guest
  })
  return [...kept, ...mine.filter((guest) => !find(base, guest) && !find(theirs, guest))]
}

/** What guests hear about when it changes. */
export const publicPart = ({ title, location, call, notes, when, rule, guests }: Edit) => JSON.stringify([title, location, call ?? null, notes, when, rule, guests.map(({ email, optional }) => [email, optional]).sort()])

export const ANSWERS = ["accepted", "tentative", "declined", "open"] as const satisfies Answer[]
export const countAnswers = (guests: Guest[]) => ANSWERS.map((answer) => [answer, guests.filter((guest) => guest.answer === answer).length] as const).filter(([, n]) => n > 0)
