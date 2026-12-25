import { TimeInput } from "@ui-sdk/react/time-input"
import { useState } from "react"
import { clock, dayOf, now, viewTz } from "../dates"
import { time } from "../grid/label"
import { firstDay, format, locale } from "../i18n"
import { DateField } from "../parts/DateField"
import { Icon } from "../parts/icons"
import { Toggle } from "../parts/Toggle"
import { ZonePicker } from "../parts/ZonePicker"
import { useGuard } from "../route"
import { cityOf } from "../zones"
import type { Hours, Schedule } from "./api"
import type { Part } from "./Bookings"
import { another, tidy } from "./hours"
import { Field, Foot, Head, TILE, TILES, Top } from "./Offers"
import { longDay, w } from "./words"

const WORK: Hours = [9 * 60, 17 * 60]
/** The 5th of January 2026 was a Monday. */
export const dayName = (index: number, weekday: "long" | "short" = "long") => format(`2026-01-${String(5 + index).padStart(2, "0")}`, { weekday })
/** The days of the week as the user counts them, with 0 for Monday. */
export const week = Array.from({ length: 7 }, (_, i) => (i + firstDay - 1) % 7)
export const hoursText = (hours: Hours[]) => hours.map(([from, until]) => `${time(from)}–${time(until)}`).join(", ") || w.off
const minutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5))

export function Schedules(part: Part) {
  const { setup, item, onItem } = part
  const schedule = setup.schedules.find((one) => one.id === item)
  if (schedule || item === "new") return <ScheduleForm key={item} {...part} schedule={schedule} />
  return (
    <>
      <Top title={w.tabs.hours} text={!setup.team ? w.hoursText : setup.schedules.length ? w.team.hoursText : w.team.noHours} add={w.newSchedule} onAdd={() => onItem("new")} />
      <ul className={TILES}>
        {setup.schedules.map((one) => (
          <li key={one.id} className={TILE}>
            <button type="button" onClick={() => onItem(one.id)} className="block w-full rounded-xl px-4 py-3.5 text-left">
              <span className="block truncate font-medium">{one.name}</span>
              <span className="block truncate text-mute">{[week.filter((day) => one.weekly[day].length).map((day) => dayName(day, "short")).join(", ") || w.off, cityOf(one.tz)].join(" · ")}</span>
            </button>
          </li>
        ))}
      </ul>
    </>
  )
}

function ScheduleForm({ setup, run, onItem, onMessage, confirm, schedule }: Part & { schedule?: Schedule }) {
  const [initial] = useState<Schedule>(() => schedule ?? { id: crypto.randomUUID(), name: "", tz: viewTz(), home: "", weekly: week.map((_, day) => (day < 5 ? [WORK] : [])), days: {} })
  const [edit, setEdit] = useState(initial)
  useGuard(edit !== initial && JSON.stringify(edit) !== JSON.stringify(initial), () => confirm(w.discardTitle, w.discardText, w.discard))
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const [day, setDay] = useState(() => dayOf(now()))
  const set = (part: Partial<Schedule>) => setEdit((now) => ({ ...now, ...part }))
  const setWeekly = (index: number, hours: Hours[]) => set({ weekly: edit.weekly.map((old, i) => (i === index ? hours : old)) })
  async function save() {
    if (!edit.name.trim()) return setError(w.nameMissing)
    const weekly = edit.weekly.map(tidy)
    const days = Object.entries(edit.days).map(([day, hours]) => [day, tidy(hours)] as const)
    if (weekly.includes(undefined) || days.some(([, hours]) => !hours)) return setError(w.wrongTime)
    setBusy(true)
    const failure = await run({ action: "saveSchedule", schedule: { ...edit, name: edit.name.trim(), home: edit.home.trim(), weekly: weekly as Hours[][], days: Object.fromEntries(days) as Schedule["days"] } })
    setBusy(false)
    if (failure) return setError(failure === "invalid" && setup.offers.some((offer) => offer.travel && offer.scheduleId === edit.id) ? w.homeWrong : w.failed)
    onMessage(w.saved)
    onItem(undefined, true)
  }
  async function remove() {
    if (setup.offers.some((offer) => (offer.who ? offer.who.scheduleId : offer.scheduleId) === edit.id)) return setError(w.scheduleUsed)
    if (!(await confirm(w.deleteSchedule, w.deleteScheduleText(edit.name)))) return
    const failure = await run({ action: "deleteSchedule", id: edit.id })
    // It can also be what one of their teams uses.
    if (failure) return setError(failure === "invalid" ? w.scheduleUsed : w.failed)
    onItem(undefined, true)
  }
  return (
    <form
      noValidate
      onSubmit={(event) => {
        event.preventDefault()
        void save()
      }}
    >
      <Head title={schedule ? schedule.name : w.newSchedule} onBack={() => onItem()} />
      <div className="gap-x-14 @5xl:grid @5xl:grid-cols-2">
      <div className="max-w-150">
      <Field label={w.scheduleName}><input value={edit.name} maxLength={100} onChange={(event) => set({ name: event.target.value })} className="field max-w-72" /></Field>
      <div className="mb-5"><div className="mb-1 font-medium">{w.zone}</div><div className="max-w-72"><ZonePicker label={w.zone} value={edit.tz} onChange={(tz) => set({ tz })} /></div></div>
      <div className="max-w-105"><Field label={w.home} text={w.homeText}><input value={edit.home} maxLength={500} autoComplete="street-address" placeholder={w.homeHint} onChange={(event) => set({ home: event.target.value })} className="field" /></Field></div>
      {week.map((index) => (
        <div key={index} role="group" aria-label={dayName(index)} className="flex items-start gap-3 border-t border-line py-2 phone:flex-wrap phone:gap-y-1.5">
          <span className="flex h-7.5 phone:h-10 w-36 items-center gap-3"><Toggle label={dayName(index)} checked={edit.weekly[index].length > 0} onChange={(on) => setWeekly(index, on ? [WORK] : [])} />{dayName(index)}</span>
          <Times name={dayName(index)} hours={edit.weekly[index]} onChange={(hours) => setWeekly(index, hours)} />
        </div>
      ))}
      </div>
      <div className="max-w-150">
      <h3 className="mt-7 font-semibold @5xl:mt-0">{w.exceptions}</h3>
      <p className="mb-2 text-mute">{w.exceptionsText}</p>
      {Object.keys(edit.days).sort().map((day) => (
        <div key={day} role="group" aria-label={longDay(day)} className="flex items-start gap-3 border-t border-line py-2 phone:flex-wrap phone:gap-y-1.5">
          <span className="flex h-7.5 phone:h-10 w-52 items-center">{longDay(day)}</span>
          <div className="flex-1"><Times name={longDay(day)} hours={edit.days[day]} onChange={(hours) => set({ days: { ...edit.days, [day]: hours } })} /></div>
          <button type="button" aria-label={w.removeException(longDay(day))} onClick={() => set({ days: Object.fromEntries(Object.entries(edit.days).filter(([other]) => other !== day)) })} className="icon-button"><Icon name="trash" /></button>
        </div>
      ))}
      <div className="mt-2 mb-6 flex items-center gap-1.5">
        <DateField label={w.exceptionDay} value={day} onChange={setDay} />
        <button type="button" disabled={day in edit.days} onClick={() => set({ days: { ...edit.days, [day]: [] } })} className="button bg-side">{w.addException}</button>
      </div>
      </div>
      </div>
      <Foot error={error} busy={busy} onCancel={() => onItem(undefined, true)} onDelete={schedule && (setup.team || setup.schedules.length > 1) ? () => void remove() : undefined} />
    </form>
  )
}

function Times({ name, hours, onChange }: { name: string; hours: Hours[]; onChange: (hours: Hours[]) => void }) {
  const next = another(hours)
  return (
    <div className="flex flex-1 items-start gap-2">
      <div className="flex min-w-44 flex-col gap-1.5">
        {hours.length === 0 && <span className="flex h-7.5 items-center text-mute">{w.off}</span>}
        {hours.map(([from, until], i) => (
          <span key={i} className="flex items-center gap-1.5">
            <TimeInput aria-label={w.from(name, i + 1)} locale={locale} className="segments" value={clock(from)} onValueChange={(time) => time && onChange(hours.map((old, j) => (j === i ? [minutes(time), old[1]] : old)))} />
            –
            {/* Midnight at the end is the end of the day. */}
            <TimeInput aria-label={w.until(name, i + 1)} locale={locale} className="segments" value={clock(until % 1440)} onValueChange={(time) => time && onChange(hours.map((old, j) => (j === i ? [old[0], minutes(time) || 1440] : old)))} />
            <button type="button" aria-label={w.removeTime(name, i + 1)} onClick={() => onChange(hours.filter((_, j) => j !== i))} className="icon-button"><Icon name="close" /></button>
          </span>
        ))}
      </div>
      {next && <button type="button" aria-label={w.addTime(name)} title={w.addTime(name)} onClick={() => onChange([...hours, next])} className="icon-button"><Icon name="plus" /></button>}
    </div>
  )
}
