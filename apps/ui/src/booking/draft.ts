import { type Call, CALLS } from "../calls"
import { t } from "../i18n"
import type { OfferSection } from "../route"
import type { Offer, Place, Question, Setup, Shown } from "./api"
import { isSlug, slugOf } from "./hours"
import { newWho, NOBODYS } from "./team"
import { w } from "./words"

export const newOffer = (setup: Setup, calendarId: string | null): Offer => {
  const title = setup.offers.length ? "" : w.firstOffer
  return {
    id: crypto.randomUUID(), slug: slugOf(title), title, description: "", places: [], minutes: 30, lengths: [], step: 30, before: 0, after: 0, notice: 240, ahead: 60, firstDay: null, lastDay: null,
    perDay: null, perWeek: null, perGuest: null, notes: "optional", questions: [], eventTitle: "", thanks: "", redirect: "", reminders: [1440], confirm: false, active: true,
    ...(setup.team ? { scheduleId: NOBODYS, calendarId: null, who: newWho(setup.team.people) } : { scheduleId: setup.schedules[0]?.id ?? "", calendarId }),
  }
}
export const hasOwnText = ({ kind }: Pick<Place, "kind">) => kind === "address" || kind === "online"
export const callsOf = ({ places }: Pick<Offer, "places">) => places.flatMap(({ kind }) => CALLS.filter((call) => call === kind))
export const hasOptions = ({ kind }: Pick<Question, "kind">) => kind === "one" || kind === "many"

/** The hours it goes by. With a team there may be none that everyone shares. */
export const scheduleOf = (offer: Offer, setup: Setup) => setup.schedules.find(({ id }) => id === (offer.who ? offer.who.scheduleId : offer.scheduleId))

/** Whatever order the server and this app put the fields in. */
export const same = (a: unknown, b: unknown) => ordered(a) === ordered(b)
const ordered = (value: unknown) => JSON.stringify(value, (_, one) => (one && typeof one === "object" && !Array.isArray(one) ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => (a < b ? -1 : 1))) : one))

/** Without what is left over from writing it. */
export const cleaned = (offer: Offer): Offer => ({
  ...offer,
  title: offer.title.trim(), eventTitle: offer.eventTitle.trim(), thanks: offer.thanks.trim(), redirect: offer.redirect.trim(), reminders: offer.reminders?.length ? offer.reminders : undefined, reminderText: offer.reminderText?.trim() || undefined, companions: offer.companions || undefined,
  lengths: offer.lengths.length > 1 ? offer.lengths : [],
  places: offer.places.map((place) => ({ ...place, text: hasOwnText(place) ? place.text.trim() : "" })),
  questions: offer.questions.map((question) => ({
    ...question, label: question.label.trim(), hint: question.hint.trim(),
    options: hasOptions(question) ? [...new Set(question.options.map((option) => option.trim()).filter(Boolean))] : [],
  })),
})

/** What keeps a cleaned one from being saved, and where that is. */
export function problemOf(offer: Offer, setup: Setup, writable: (calendar: string | null) => boolean, makes: (call: Call, calendar: string | null) => boolean): { section: OfferSection; text: string } | undefined {
  const at = (section: OfferSection, text: string) => ({ section, text })
  if (!offer.title) return at("setup", w.titleMissing)
  if (!isSlug(offer.slug)) return at("setup", w.slugWrong)
  if (setup.offers.some((one) => one.id !== offer.id && one.slug === offer.slug)) return at("setup", w.slugTaken)
  if (offer.places.some((place) => hasOwnText(place) && !place.text)) return at("setup", w.placeEmpty)
  if (offer.places.some(({ kind, text }) => kind === "online" && !isLink(text))) return at("setup", w.linkMissing)
  if (offer.travel && offer.places.some(({ kind, text }) => kind === "address" && !hasPostcode(text))) return at("setup", w.placeCode)
  if (offer.who && offer.active && !offer.who.everyone && !offer.who.hosts.some(({ id }) => setup.team?.people.some((one) => one.id === id))) return at("times", w.team.nobodyPicked)
  if (!offer.who && offer.active && !writable(offer.calendarId)) return at("setup", w.needsCalendar)
  const call = !offer.who && callsOf(offer).find((one) => !makes(one, offer.calendarId))
  if (offer.active && call) return at("setup", w.callCalendar(t.services[call]))
  for (const { label, options, ...question } of offer.questions) {
    if (!label) return at("form", w.questionEmpty)
    if (hasOptions(question) && !options.length) return at("form", w.optionsEmpty(label))
    if (options.length > 50 || options.some((option) => option.length > 200)) return at("form", w.optionsWrong(label))
  }
  if (offer.questions.reduce((sum, { label }) => sum + label.length, 0) > 7000) return at("form", w.questionsLong)
  if (offer.redirect && !/^https:\/\/[^\s/]\S*$/.test(offer.redirect)) return at("after", w.redirectWrong)
  const hours = scheduleOf(offer, setup)
  if (offer.travel && (hours || !offer.who) && !hasPostcode(hours?.home ?? "")) return at("limits", w.homeNeeded)
  if (offer.firstDay && offer.lastDay && offer.firstDay > offer.lastDay) return at("limits", w.periodWrong)
}

export const isLink = (text: string) => text.split(/\s+/).some((word) => word.includes("://") || /^[^/]+\.[a-z]{2,}\//i.test(word))
/** Whether the way there can be guessed. Only the server knows all codes. */
export const hasPostcode = (text: string) => /(^|[\s,;(])((d|de|a|at|ch)-)?\d{4,5}[\s,;)]+\p{L}/iu.test(text)
/** What visitors would see of it, as the server does it. */
export function shownOf(draft: Offer): Shown {
  const { slug, title, description, places, minutes, lengths, confirm, notes, questions, companions, travel } = cleaned(draft)
  return {
    slug, title: title || w.newOffer, description, minutes, lengths, confirm, notes, companions, travel: Boolean(travel),
    places: places.filter((place) => !hasOwnText(place) || place.text).map((place) => (place.kind === "online" || isLink(place.text) ? { ...place, kind: "online", text: "" } : place)),
    questions: questions.filter(({ label }) => label),
  }
}
/** Only what the free times depend on, so that a half-written text does not matter. */
export const timesOf = (offer: Offer): Offer => ({
  ...cleaned(offer), title: "x", slug: "x", description: "", questions: [],
  // With travel times they depend on the places. Unfinished ones would be refused.
  places: offer.travel ? cleaned(offer).places.filter(({ kind, text }) => kind === "address" ? text && !isLink(text) : kind !== "online" || isLink(text)) : [],
  eventTitle: "", thanks: "", redirect: "", reminders: undefined, reminderText: undefined, notes: "no", confirm: false, active: true, calendarId: null,
})
