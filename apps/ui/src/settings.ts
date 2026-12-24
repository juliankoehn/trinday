import { useEffect, useMemo, useState } from "react"
import { LANGUAGE_CHOSEN } from "./api"
import type { Call } from "./calls"
import { setViewTz } from "./dates"
import { guessPlace, type Place } from "./holidays"

/** Belong to this device. */
export type Settings = {
  theme: "light" | "dark" | "system"
  preview: boolean
  notify: boolean
  background: boolean
  /** Minutes before a new event with a time; `null` for none. */
  remind: number | null
  /** The same for a whole day. */
  remindAllDay: number | null
  /** The calendar for new events; `null` or one that is gone leaves it to the app. */
  homeCalendar: string | null
  /** Where a new event with a time takes place. `text` only counts for `text`. */
  usualPlace: { kind: "none" | "text" | Call; text: string }
  /** Shown beside the own time. */
  zones: string[]
  weekends: boolean
  /** Height of an hour in pixels. */
  hour: number
  /** Where the user lives; `null` is guessed. */
  place: Place | null
  /** Countries whose holidays are shown too. */
  moreHolidays: Place[]
  /** Countries whose holidays are switched off for now. */
  hiddenHolidays: string[]
  /** `null` follows the system. */
  tz: string | null
  /** `null` follows the system. Read by `i18n` before anything is drawn. */
  language: string | null
}
const DEFAULTS: Settings = { theme: "light", preview: true, notify: true, background: true, remind: 10, remindAllDay: null, homeCalendar: null, usualPlace: { kind: "none", text: "" }, zones: [], weekends: true, hour: 54, place: null, moreHolidays: [], hiddenHolidays: [], tz: null, language: null }

/** A zone this system does not know would break every time on screen. */
function known(tz: string | null) {
  try {
    return tz && new Intl.DateTimeFormat("en", { timeZone: tz }) && tz
  } catch {
    return null
  }
}

/** The own country first. */
export const placesOf = ({ place, moreHolidays }: Pick<Settings, "place" | "moreHolidays">) => {
  const own = place ?? guessPlace()
  return [...(own ? [own] : []), ...moreHolidays.filter(({ country }) => country !== own?.country)]
}

function load(): Settings {
  try {
    const settings: Settings = { ...DEFAULTS, ...JSON.parse(localStorage.getItem("settings") ?? "{}") }
    return { ...settings, tz: known(settings.tz) }
  } catch {
    return DEFAULTS
  }
}

export const zoom = (hour: number, steps: number) => Math.round(Math.min(160, Math.max(28, hour * 1.12 ** steps)) * 10) / 10

export function useSettings() {
  const [settings, setSettings] = useState(load)
  // Before anything below reads the clock.
  useMemo(() => setViewTz(settings.tz), [settings.tz])
  useEffect(() => localStorage.setItem("settings", JSON.stringify(settings)), [settings])
  const [language] = useState(settings.language)
  useEffect(() => {
    if (settings.language === language) return
    localStorage.setItem(LANGUAGE_CHOSEN, "true")
    location.reload()
  }, [settings.language])
  useEffect(() => {
    const system = matchMedia("(prefers-color-scheme: dark)")
    const show = () => {
      document.documentElement.dataset.theme = settings.theme === "system" ? (system.matches ? "dark" : "light") : settings.theme
    }
    show()
    system.addEventListener("change", show)
    return () => system.removeEventListener("change", show)
  }, [settings.theme])
  return [settings, (part: Partial<Settings>) => setSettings((now) => ({ ...now, ...part }))] as const
}
