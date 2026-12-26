import { Calendar, CalendarDay, CalendarGrid, CalendarHeading, CalendarNext, CalendarPrevious, CalendarWeekday, CalendarWeekdays, CalendarWeeks } from "@ui-sdk/react/calendar"
import { useEffect, useMemo, useRef, useState } from "react"
import { inTz, longDay, w } from "../booking/words"
import { firstDay, formatTime, locale, t } from "../i18n"
import { Icon } from "../parts/icons"
import { ZonePicker } from "../parts/ZonePicker"
import { offsetOf } from "../zones"
import { PublicError, type Range, type Trouble } from "./api"
import { troubleText } from "./Picker"

const later = (month: string, n: number) => new Date(Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5)) - 1 + n, 1)).toISOString().slice(0, 7)
/** The weeks at both ends show up to six days of other months, and every zone is within a day of UTC. The server gives 45 days at most. */
const AROUND = 7 * 86_400_000
export const rangeOf = (month: string): Range => ({
  from: new Date(Date.parse(`${month}-01T00:00Z`) - AROUND).toISOString(),
  to: new Date(Date.parse(`${later(month, 1)}-01T00:00Z`) + AROUND).toISOString(),
})
/** How far to look for the first free time by itself. */
const LOOK_AHEAD = 3

type Props = { tz: string; onTz: (tz: string) => void; /** Must stay the same between renders. */ load: (range: Range) => Promise<string[]>; /** Changes when the times have to be read again. */ round: number; onPick: (start: string) => void }

/** A month, and the free times of the chosen day. */
export function Slots({ tz, onTz, load, round, onPick }: Props) {
  const current = inTz(new Date().toISOString(), tz).slice(0, 7)
  const [month, setMonth] = useState(current)
  const [day, setDay] = useState<string>()
  const [slots, setSlots] = useState<string[]>()
  const [trouble, setTrouble] = useState<Trouble>()
  const [again, setAgain] = useState(0)
  const searching = useRef(true)
  const times = useRef<HTMLHeadingElement>(null)
  useEffect(() => {
    let live = true
    setSlots(undefined)
    setTrouble(undefined)
    load(rangeOf(month)).then(
      (next) => {
        if (!live) return
        if (searching.current && !next.some((slot) => inTz(slot, tz).startsWith(month)) && month < later(current, LOOK_AHEAD)) return setMonth(later(month, 1))
        searching.current = false
        setSlots(next)
      },
      (error) => live && setTrouble(error instanceof PublicError ? error.kind : "unreachable"),
    )
    return () => void (live = false)
  }, [load, month, round, again])

  const byDay = useMemo(() => {
    const days = new Map<string, string[]>()
    for (const slot of slots ?? []) {
      const key = inTz(slot, tz).slice(0, 10)
      days.set(key, [...(days.get(key) ?? []), slot])
    }
    return days
  }, [slots, tz])
  const chosen = day && byDay.get(day)
  /** When the clocks go back, an hour comes twice. */
  const nameOf = (slot: string) => {
    const name = formatTime(inTz(slot, tz))
    return (chosen || []).some((other) => other !== slot && formatTime(inTz(other, tz)) === name) ? `${name} (${offsetOf(tz, slot)})` : name
  }
  const empty = slots && ![...byDay.keys()].some((key) => key.startsWith(month))
  return (
    <div className="grid gap-x-8 gap-y-6 @xl:grid-cols-[17.5rem_minmax(0,1fr)]">
      <div>
        <Calendar
          aria-label={w.pickDay} value={day ?? null} month={month} min={`${current}-01`} locale={locale} weekStartsOn={firstDay % 7} unavailable={(date: string) => !byDay.has(date)}
          onMonthChange={(next) => {
            searching.current = false
            setMonth(next)
          }}
          onValueChange={(value) => {
            if (!value) return
            setDay(value as string)
            // On a small screen the times are further down.
            requestAnimationFrame(() => times.current?.scrollIntoView({ block: "nearest" }))
          }}
        >
          <div className="mb-2 flex h-9 items-center">
            <CalendarHeading className="flex-1 pl-1.5 text-[15px] font-semibold" />
            <CalendarPrevious aria-label={t.previousMonth} className="icon-button size-9 disabled:opacity-30"><Icon name="left" /></CalendarPrevious>
            <CalendarNext aria-label={t.nextMonth} className="icon-button size-9"><Icon name="right" /></CalendarNext>
          </div>
          <CalendarGrid aria-busy={!slots} className="w-full table-fixed border-collapse text-center">
            <CalendarWeekdays>{(index) => <CalendarWeekday index={index} className="pb-1.5 text-xs font-medium text-mute" />}</CalendarWeekdays>
            <CalendarWeeks>
              {(cell) => (
                <CalendarDay value={cell.date} className="group/day p-0.5 not-data-unavailable:cursor-pointer">
                  <span className="mx-auto grid size-9 place-items-center rounded-full bg-hover font-semibold group-hover/day:bg-line group-data-selected/day:bg-brand group-data-selected/day:text-on-brand group-data-unavailable/day:bg-transparent group-data-unavailable/day:font-normal group-data-unavailable/day:text-mute">
                    {Number(cell.date.slice(8))}
                  </span>
                </CalendarDay>
              )}
            </CalendarWeeks>
          </CalendarGrid>
        </Calendar>
        <div className="mt-3 flex items-center gap-1.5"><ZonePicker label={t.zone} value={tz} at={chosen?.[0] ?? `${month}-15T12:00:00Z`} onChange={onTz} /></div>
      </div>
      <div className="min-w-0">
        {trouble ? (
          <div role="alert"><p>{troubleText(trouble)}</p><button type="button" onClick={() => setAgain(again + 1)} className="button mt-3 bg-side">{w.retry}</button></div>
        ) : chosen ? (
          <>
            <h2 ref={times} className="mb-3 flex min-h-9 items-center text-[15px] font-semibold">{longDay(day)}</h2>
            <ul className="grid grid-cols-[repeat(auto-fill,minmax(5.5rem,1fr))] gap-2">
              {chosen.map((slot) => (
                <li key={slot}><button type="button" onClick={() => onPick(slot)} className="h-10 w-full rounded-[9px] border border-edge/60 font-semibold hover:border-ink hover:bg-hover">{nameOf(slot)}</button></li>
              ))}
            </ul>
          </>
        ) : empty ? (
          <div className="pt-2"><p className="text-mute">{w.noneInMonth}</p><button type="button" onClick={() => setMonth(later(month, 1))} className="button mt-3 bg-side">{w.nextMonth}</button></div>
        ) : (
          <p className="pt-2 text-mute">{slots ? w.pickHint : w.loading}</p>
        )}
      </div>
    </div>
  )
}
