import { useEffect, useMemo, useState } from "react"
import type { Calendar } from "../api"
import type { CalendarEvent, Occurrence } from "../core"
import { addDays, viewTz } from "../dates"
import { locale } from "../i18n"
import ZONES from "./zones.json"

/** `region` is empty for the holidays of the whole country. */
export type Place = { country: string; region: string }
type Day = { day: string; /** A bit for each year from `FIRST` on. */ years: number; en: string; de?: string; /** Regions that alone have it. */ only?: string[]; /** Regions that do not have it. */ without?: string[] }
type Country = { regions: [code: string, name: string][]; days: Day[] }

/** The years `scripts/build-holidays` writes. */
export const FIRST = 2020
export const LAST = 2040

const files = Object.fromEntries(Object.entries(import.meta.glob<Country>("./data/*.json", { import: "default" })).map(([path, load]) => [path.slice(-7, -5), load]))
const names = new Intl.DisplayNames([locale], { type: "region" })
export const countryName = (code: string) => names.of(code) ?? code
export const countries = Object.keys(files).sort((a, b) => countryName(a).localeCompare(countryName(b), locale))

/** Where the user probably is. The language alone would put every English speaker into the United States. */
export function guessPlace(tz = viewTz(), language = navigator.language): Place | null {
  const country = (ZONES as Record<string, string>)[tz] ?? new Intl.Locale(language).region
  return country && files[country] ? { country, region: "" } : null
}

const ID = "holidays:"
export const isHoliday = (calendarId: string) => calendarId.startsWith(ID)
const applies = (day: Day, region: string) => (day.only ? day.only.includes(region) : !day.without?.includes(region))

export function holidaysOf({ country, region }: Place, { days }: Country, years: number[]): CalendarEvent[] {
  return years.filter((year) => year >= FIRST && year <= LAST).flatMap((year) =>
    days.flatMap((day, i) => {
      if (!(day.years & (1 << (year - FIRST))) || !applies(day, region)) return []
      const start = `${year}-${day.day}`
      return [{
        id: `${ID}${country}:${year}:${i}`, calendarId: ID + country, title: (locale.startsWith("de") && day.de) || day.en, location: "", notes: "", reminders: [], color: null, free: true, private: false,
        guests: [], answer: null, when: { kind: "allDay" as const, start, end: addDays(start, 1) }, rule: null, exceptions: [], task: null, version: 0,
      }]
    }),
  )
}

function useCountries(codes: string[]) {
  const [loaded, setLoaded] = useState<Record<string, Country>>({})
  const wanted = codes.filter((code) => files[code]).join()
  useEffect(() => {
    let current = true
    for (const code of wanted ? wanted.split(",") : []) void files[code]().then((data) => current && setLoaded((now) => (now[code] ? now : { ...now, [code]: data })), () => {})
    return () => void (current = false)
  }, [wanted])
  return loaded
}
export const useRegions = (country?: string) => useCountries(country ? [country] : [])[country ?? ""]?.regions ?? []

/** Calendars to read only that exist nowhere but on screen, and what they hold between two days. */
export function useHolidays(places: Place[], hidden: string[], from: string, to: string) {
  const loaded = useCountries(places.map(({ country }) => country))
  const [first, last] = [Number(from.slice(0, 4)), Number(to.slice(0, 4))]
  return useMemo(() => {
    const calendars = new Map<string, Calendar>(places.map(({ country }) => [ID + country, { id: ID + country, name: countryName(country), color: "gray", visible: !hidden.includes(country), readOnly: true, version: 0 }]))
    const years = Array.from({ length: last - first + 1 }, (_, i) => first + i)
    const events = new Map(places.flatMap((place) => (loaded[place.country] ? holidaysOf(place, loaded[place.country], years) : [])).map((event) => [event.id, event]))
    const occurrences: Occurrence[] = [...events.values()]
      .filter(({ calendarId, when }) => calendars.get(calendarId)!.visible && when.end > from && when.start < to)
      .map(({ id, rule: _, exceptions: __, task: ___, version: ____, when, ...details }) => ({ ...details, eventId: id, original: null, start: when.start, end: when.end, allDay: true, done: null, meeting: null }))
    return { calendars, events, occurrences }
  }, [loaded, JSON.stringify(places), hidden.join(), from, to])
}
