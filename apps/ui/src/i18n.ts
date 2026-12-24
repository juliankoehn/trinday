import { clock } from "./dates"
import { choose, filled, forMac, textsOf } from "./texts"

// Adding a language is adding its file. Only the one in use is loaded, and English for what it lacks.
const files = import.meta.glob<{ default: Record<string, unknown> }>("./locales/*.json")
const read = async (lang: string) => (await files[`./locales/${lang}.json`]()).default
export const languages = Object.keys(files).map((path) => path.slice(10, -5)).sort()

/** Chosen in the settings of this device. */
function chosen(): string[] {
  try {
    const { language } = JSON.parse(localStorage.getItem("settings") ?? "{}")
    return languages.includes(language) ? [language] : []
  } catch {
    return []
  }
}
const own = navigator.languages.length ? navigator.languages : [navigator.language]
const [wish] = chosen()
/** The region stays that of the system, so English in Germany still starts the week on Monday. */
const here = (tag: string) => (tag.includes("-") ? tag : own[0].split("-")[0] === tag ? own[0] : `${tag}-${new Intl.Locale(own[0]).maximize().region ?? "001"}`)
export const { lang, locale } = choose(wish ? [here(wish)] : own, languages)
const english = await read("en")
const words = lang === "en" ? english : filled(await read(lang), english)
const texts = textsOf(/^(Mac|iP)/.test(navigator.platform) ? forMac(words) : words, lang)

export const t = {
  ...texts,
  remindDay: (days: number, minutes: number) => texts.remindDay(days, formatTime(`2000-01-01T${clock(minutes)}`)),
  duration: (minutes: number) => (minutes ? texts.duration(Math.floor(minutes / 60), minutes % 60).trim() : texts.noDuration),
}

type WeekInfo = { firstDay: number }
const info = new Intl.Locale(locale) as Intl.Locale & { getWeekInfo?(): WeekInfo; weekInfo?: WeekInfo }
/** 1 is Monday, 7 is Sunday. */
export const firstDay = (info.getWeekInfo?.() ?? info.weekInfo)?.firstDay ?? 1

const formats = new Map<string, Intl.DateTimeFormat>()
/** Formats a day or a local time. It is read as UTC so no zone can shift it. */
export function format(time: string, options: Intl.DateTimeFormatOptions) {
  const key = JSON.stringify(options)
  if (!formats.has(key)) formats.set(key, new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }))
  return formats.get(key)!.format(new Date(time.length === 10 ? `${time}T00:00Z` : `${time}Z`))
}
export const formatTime = (time: string) => format(time, { hour: "numeric", minute: "2-digit" })
const twelve = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions().hour12
/** For the narrow column beside the grid: "10 AM" for a full hour, and "10:42" for the line of now, which stands between two of them. */
export const axisTime = (time: string, now = false) =>
  !twelve ? formatTime(time) : now ? formatTime(time).replace(/\s?[AP]M$/i, "") : time.endsWith(":00") ? format(time, { hour: "numeric" }) : formatTime(time)

export function isoWeek(day: string) {
  const date = new Date(`${day}T00:00Z`)
  date.setUTCDate(date.getUTCDate() + 4 - (date.getUTCDay() || 7))
  return Math.ceil(((date.getTime() - Date.UTC(date.getUTCFullYear(), 0, 1)) / 86_400_000 + 1) / 7)
}
