import { IntlMessageFormat } from "intl-messageformat"
import type en from "./locales/en.json"

/** Texts with values in them, and the order in which the code gives them. They are written as ICU messages, so every language can have its own plurals. */
const VALUES = {
  weekNumber: ["n"], more: ["n"], showDay: ["day"], editCalendar: ["name"], every: ["n", "unit"], units: ["n", "unit"], onDays: ["days"], onMonthday: ["day"], onNth: ["nth", "day"],
  untilDay: ["day"], times: ["n"], pickDate: ["name"], less1: ["name"], more1: ["name"], deleteText: ["title"], deleteCalendarText: ["name", "n"], calendarDeleted: ["n"],
  updateReady: ["version"], version: ["version"], signOutUnsent: ["n"], exportFolder: ["day"], exported: ["failed"], deleteAccountWarning: ["calendars", "events"], account: ["name"],
  otherAccountText: ["n"], waiting: ["n"], issues: ["n"], changedDates: ["n"], unreadable: ["n"], remindAfter: ["n"], remindBefore: ["n", "unit"], remindDay: ["days", "time"],
  addCall: ["service"], joinWith: ["service"], joinNamed: ["title"], days: ["n"], untilDate: ["day"], holidaysIn: ["country"], holidaySource: ["first", "last"], removeZone: ["city"], elsewhere: ["time", "city"],
  set: ["n"], emptySet: ["n"], doneTasks: ["n"], dueOn: ["day"], duration: ["hours", "minutes"], markDone: ["title"], connectTo: ["name"], connected: ["name"], grantStart: ["name"], grantRefused: ["name"], grantAway: ["name"], grantMissing: ["name"], approvalText: ["name"], approvalMessage: ["name", "link"], madeBy: ["maker"],
  viaAccount: ["name", "account"], connectAccount: ["account"], synced: ["time"], mirrorPair: ["source", "target"], mirrorTitledText: ["name"], mirrorLeftIn: ["name"], mirrorRefused: ["n"], mirrorLeft: ["n"], disconnectNamed: ["account"], refusedByProvider: ["n"], removeGuest: ["name"],
  attendance: ["name", "optional"], switchAttendance: ["optional"], noAddress: ["text"], guestCount: ["n"], answerCount: { accepted: ["n"], tentative: ["n"], declined: ["n"], open: ["n"] },
  billing: { prices: { month: ["price"], year: ["price"] }, sums: { month: ["n", "price", "sum"], year: ["n", "price", "sum"] }, buy: ["plan"], tryingUntil: ["day"], nextOn: ["day"], endsOn: ["day"], cancelTitle: ["plan"], cancelText: ["day"] },
  planEnd: { soonTitle: ["day"], needs: ["what"], both: ["one", "other"], notice: ["day"], offers: ["n"], copies: ["n"] },
  assistants: { used: ["day"], since: ["day"], disconnectNamed: ["name"], disconnectTitle: ["name"], gone: ["name"], ask: ["name"], account: ["email"] },
  invitedBy: ["name"], propose: { text: ["name"] }, tellGuests: { invite: ["n"], change: ["n"], cancel: ["n"] },
  booking: { andMore: ["n"], upTo: ["n"], nameOf: ["n"], emailOf: ["n"], removeCompanion: ["n"], simplifyTitle: ["title"], simplifyText: ["what"], pausedNeeds: ["what"], callCalendar: ["service"], callSoon: ["service"], activeName: ["title"], minutes: ["n", "unit"], deleteOfferText: ["title"], deleteScheduleText: ["name"], addTime: ["day"], removeTime: ["day", "n"], from: ["day", "n"], until: ["day", "n"], removeException: ["day"], tellText: ["email"], tellByMail: ["email"], waitingCount: ["n"], bookWith: ["name"], needsYes: ["name"], askedText: ["name"], askedMail: ["name"], keepMail: ["email"], askHost: ["name"], moveNeedsYes: ["name"], notifyText: ["email"], placeChoice: ["n"], answerMissing: ["question"], answerWrong: ["question"], optional: ["question"], placeKind: ["n"], placeInput: ["n"], removePlace: ["n"], exceptionCount: ["n"], moveUp: ["question"], moveDown: ["question"], removeQuestion: ["question"], optionsEmpty: ["question"], optionsWrong: ["question"], limitDay: ["n"], questionCount: ["n"], noticeShort: ["time"], tooFar: ["name"], homeShared: ["name"], team: { pausing: ["day"], together: ["names"], noCall: ["service"], priority: ["name"], share: ["name"], roleOf: ["name"], partOf: ["name"], ledBy: ["name"], goOnWithout: ["name"], invitedMail: ["email"], invitedLink: ["email"], invitedUntil: ["day"], removeNamed: ["name"], removeText: ["name"], joinTitle: ["name"], joinAs: ["email"], with: ["name"], passedTo: ["name"], whatWith: ["name"], staysWith: ["name"], exportFolder: ["name", "day"] } },
} as const

type Value = string | number | boolean
/** One value for each name. */
type Given<Names extends readonly string[]> = { -readonly [I in keyof Names]: Value }
type Texts<T, V> = {
  [K in keyof T]: K extends keyof V ? (V[K] extends readonly string[] ? (...values: Given<V[K]>) => string : Texts<T[K], V[K]>) : T[K]
}
type Tree = { [key: string]: unknown }
const isTree = (value: unknown): value is Tree => typeof value === "object" && value !== null && !Array.isArray(value)

/** What a language does not have yet comes from the other one. */
export const filled = (texts: Tree, from: Tree): Tree =>
  Object.fromEntries(Object.entries(from).map(([key, value]) => [key, isTree(value) ? filled(isTree(texts[key]) ? texts[key] : {}, value) : (texts[key] ?? value)]))

function build(texts: Tree, values: Tree, lang: string): Tree {
  return Object.fromEntries(Object.entries(texts).map(([key, text]) => {
    const names = values[key]
    if (isTree(text)) return [key, build(text, isTree(names) ? names : {}, lang)]
    if (!Array.isArray(names)) return [key, text]
    let message: IntlMessageFormat | undefined
    return [key, (...given: Value[]) => {
      message ??= new IntlMessageFormat(text as string, lang, undefined, { ignoreTag: true })
      return String(message.format(Object.fromEntries(names.map((name, i) => [name, given[i]]))))
    }]
  }))
}
export const textsOf = (texts: Tree, lang: string) => build(texts, VALUES as unknown as Tree, lang) as Texts<typeof en, typeof VALUES>

/** A Mac has other keys, and people there look for their signs. */
export function forMac<T extends Tree>(texts: T): T {
  const word = (key: unknown) => new RegExp(`\\b${key}\\b`, "g")
  return JSON.parse(JSON.stringify(texts).replace(word(texts.controlKey), "⌘").replace(word(texts.deleteKey), "⌫").replace(/\bAlt \+/g, "⌥ +"))
}

/** The first wanted language that there are texts for, and the wanted tag it came from, which knows more about dates. */
export function choose(wanted: readonly string[], available: string[]): { lang: string; locale: string } {
  for (const locale of wanted) {
    const lang = [locale, locale.split("-")[0]].map((tag) => available.find((one) => one.toLowerCase() === tag.toLowerCase())).find(Boolean)
    if (lang) return { lang, locale }
  }
  return { lang: "en", locale: wanted[0] ?? "en" }
}
