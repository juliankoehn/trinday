import { PopoverTitle } from "@ui-sdk/react/popover"
import { TimeInput } from "@ui-sdk/react/time-input"
import { type FormEvent, useId, useState } from "react"
import { flushSync } from "react-dom"
import type { Calendar, Connection } from "../api"
import { type Call, CALLS, MAKERS } from "../calls"
import { type Edit, meetingOf, viewTz, type When } from "../core"
import type { Contact } from "../guests"
import { addDays, dayOf, daysBetween, minutesOf, timeAt } from "../dates"
import { locale, t } from "../i18n"
import { adapt, ALL_DAY, describeMinutes, MAX_REMINDERS, tidy, TIMED } from "../reminders"
import { describeRule, follow, presets } from "../rule"
import { ZonePicker } from "./ZonePicker"
import { Choice, Swatch } from "./Choice"
import { ColorPicker } from "./ColorPicker"
import { DateField } from "./DateField"
import { GuestField } from "./Guests"
import { Sign, signOfService } from "./brands"
import { Icon } from "./icons"
import { RepeatDialog } from "./RepeatDialog"
import { DueField } from "./Tasks"
import { Toggle } from "./Toggle"
import { nameOf as serviceName } from "../catalog"
import { joinMeeting, placeOf, showOnMap } from "../shell"
import { cityOf, zoneOf } from "../zones"

type Props = {
  edit: Edit
  /** The date of the series being edited. */
  original: string | null
  isNew: boolean
  calendars: Calendar[]
  connections: Connection[]
  contacts: Contact[]
  /** Whether guests know the event already. They hear from the provider of its calendar, so it has to stay there. */
  announced: boolean
  defaults: (calendarId: string, allDay: boolean) => number[]
  error?: string
  onChange: (edit: Edit) => void
  onSave: () => void
  onCancel: () => void
  onDelete: () => void
}

/** The last day an event covers, as people read it. */
const lastDay = (when: When) => (when.kind === "allDay" ? addDays(when.end, -1) : dayOf(when.end))

export const endsBeforeStart = ({ when }: Edit) => (when.kind === "allDay" ? when.end <= when.start : when.end < when.start)

/** Moving the start keeps the length. */
function withStart(when: When, day: string, time: string): When {
  if (when.kind === "allDay") return { ...when, start: day, end: addDays(day, Math.max(1, daysBetween(when.start, when.end))) }
  const length = daysBetween(dayOf(when.start), dayOf(when.end)) * 1440 + minutesOf(when.end) - minutesOf(when.start)
  const start = `${day}T${time}`
  return { ...when, start, end: timeAt(day, minutesOf(start) + Math.max(0, length)) }
}

function toggleAllDay(when: When, timed?: When): When {
  if (when.kind === "timed") return { kind: "allDay", start: dayOf(when.start), end: addDays(dayOf(when.end), when.end.endsWith("T00:00") && when.end > when.start ? 0 : 1) }
  if (timed && JSON.stringify(toggleAllDay(timed)) === JSON.stringify(when)) return timed
  return { kind: "timed", start: `${when.start}T09:00`, end: `${lastDay(when)}T10:00`, tz: viewTz() }
}

const row = "grid grid-cols-[80px_minmax(0,1fr)] items-center gap-2 phone:grid-cols-[88px_minmax(0,1fr)]"
const label = "text-mute"

function Reminders({ reminders, allDay, onChange }: { reminders: number[]; allDay: boolean; onChange: (next: number[]) => void }) {
  const known = allDay ? ALL_DAY : TIMED
  const free = known.find((minutes) => !reminders.includes(minutes))
  return (
    <div role="group" aria-label={t.reminder} className={`${row} items-start`}>
      <span className={`${label} pt-1.5`}>{t.reminder}</span>
      <span className="flex gap-1.5">
        <span className="flex min-w-0 flex-1 flex-col gap-1.5">
          {(reminders.length ? reminders : [undefined]).map((minutes) => {
            const options = tidy([...known.filter((other) => !reminders.includes(other)), ...(minutes === undefined ? [] : [minutes])])
            return (
              <Choice
                key={minutes ?? "none"}
                label={t.reminder}
                value={String(minutes ?? "none")}
                items={[{ value: "none", label: t.noReminder }, ...options.map((value) => ({ value: String(value), label: describeMinutes(value, allDay) }))]}
                onChange={(next) => onChange(tidy([...reminders.filter((other) => other !== minutes), ...(next === "none" ? [] : [Number(next)])]))}
              />
            )
          })}
        </span>
        {reminders.length > 0 && reminders.length < MAX_REMINDERS && free !== undefined && (
          <button type="button" aria-label={t.addReminder} title={t.addReminder} onClick={() => onChange(tidy([...reminders, free]))} className="icon-button"><Icon name="plus" /></button>
        )}
      </span>
    </div>
  )
}

export function Editor({ edit, original, isNew, calendars, connections, contacts, announced, defaults, error, onChange, onSave, onCancel, onDelete }: Props) {
  const { when } = edit
  const [repeating, setRepeating] = useState(false)
  // Switching to all day and back brings the time back.
  const [timed, setTimed] = useState<Pick<Edit, "when" | "reminders">>()
  const start = when.start
  const anchor = dayOf(original ?? start)
  const rules = [...new Set([...presets(anchor), ...(edit.rule ? [edit.rule] : [])])]
  // Typing a date passes through other days, so the rule always follows from the day it was chosen on.
  const [chosen, setChosen] = useState({ rule: edit.rule, day: anchor })
  const [zoned, setZoned] = useState(when.kind === "timed" && when.tz !== viewTz())
  // The dates of a series belong to its zone.
  const canZone = when.kind === "timed" && (isNew || !original)
  const allDay = when.kind === "allDay"
  /** Reminders nobody touched follow the calendar and the kind of event. */
  const untouched = isNew && JSON.stringify(edit.reminders) === JSON.stringify(defaults(edit.calendarId, allDay))
  const early = endsBeforeStart(edit)
  const connection = connections.find((one) => one.id === calendars.find((calendar) => calendar.id === edit.calendarId)?.connection)
  const [guestText, setGuestText] = useState("")
  const [noAddress, setNoAddress] = useState(false)
  /** Nobody would write to the guests. */
  const unsent = edit.guests.length > 0 && !connection
  const meeting = meetingOf(edit.location, edit.notes)
  const place = placeOf(edit.location)
  const locationId = useId()
  const makesCalls = (call: Call, calendar: Calendar) => connections.some((one) => one.id === calendar.connection && one.provider === MAKERS[call])
  /** Where the call can be made. An event that exists stays in its calendar. */
  const homeOf = (call: Call) => {
    const able = calendars.filter((calendar) => makesCalls(call, calendar) && (isNew || calendar.id === edit.calendarId))
    return able.find((calendar) => calendar.id === edit.calendarId) ?? able.find((calendar) => calendar.visible) ?? able[0]
  }
  /** Microsoft keeps the way into the call in the notes and refuses to change them. */
  const notesFixed = !isNew && connection?.provider === MAKERS.teams && meeting?.service === "teams" && meetingOf("", edit.notes)?.service === "teams"
  const calls = edit.location || edit.task || original ? [] : CALLS.filter(homeOf)
  const moveTo = (calendarId: string): Partial<Edit> => ({ calendarId, reminders: untouched ? defaults(calendarId, allDay) : edit.reminders })
  const set = (part: Partial<Edit>) => onChange({ ...edit, ...part })
  const setStart = (day: string, time: string) => set({ when: withStart(when, day, time), rule: isNew ? follow(chosen.rule, chosen.day, day, zoneOf(when)) : edit.rule })
  const setRule = (rule: string | null) => {
    setChosen({ rule, day: anchor })
    set({ rule })
  }
  const setEnd = (day: string, time: string) => set({ when: when.kind === "allDay" ? { ...when, end: addDays(day, 1) } : { ...when, end: `${day}T${time}` } })

  /** Calendars of different accounts often have the same name. */
  const nameOf = (calendar: Calendar) => {
    const connection = connections.find((one) => one.id === calendar.connection)
    return connection ? `${calendar.name} (${serviceName(connection.provider)})` : calendar.name
  }

  function submit(event: FormEvent) {
    event.preventDefault()
    setNoAddress(guestText.trim() !== "")
    if (!early && !unsent && !guestText.trim()) onSave()
  }
  return (
    <>
    <form onSubmit={submit} className="flex flex-col gap-2.5" data-editor="">
      <PopoverTitle className="sr-only">{isNew ? t.newEventTitle : t.event}</PopoverTitle>
      <input
        aria-label={t.eventTitle}
        placeholder={t.addTitle}
        value={edit.title}
        maxLength={1000}
        onChange={(event) => set({ title: event.target.value })}
        className="-mx-1 h-9 rounded-[7px] px-1 text-[17px] font-semibold outline-0 placeholder:font-medium"
      />
      {meeting && (
        <button type="button" onClick={() => joinMeeting(meeting.url)} className="button justify-center bg-side">
          <Sign name={signOfService(meeting.service)} /> {t.join} <span className="font-normal text-mute">{t.services[meeting.service]}</span>
        </button>
      )}
      <div role="group" aria-label={t.from} className={row}>
        <span className={label}>{t.from}</span>
        <span className="flex flex-wrap gap-1.5">
          <DateField label={t.startDate} value={dayOf(start)} onChange={(day) => setStart(day, start.slice(11))} />
          {when.kind === "timed" && <TimeInput aria-label={t.startTime} locale={locale} className="segments" value={start.slice(11)} onValueChange={(time) => time && setStart(dayOf(start), time)} />}
          {canZone && !zoned && <button type="button" aria-label={t.zone} title={t.zone} onClick={() => setZoned(true)} className="icon-button text-mute"><Icon name="zone" /></button>}
        </span>
      </div>
      <div role="group" aria-label={t.to} className={row}>
        <span className={label}>{t.to}</span>
        <span className="flex flex-wrap gap-1.5">
          <DateField label={t.endDate} value={lastDay(when)} onChange={(day) => setEnd(day, when.end.slice(11))} />
          {when.kind === "timed" && <TimeInput aria-label={t.endTime} locale={locale} className="segments" value={when.end.slice(11)} onValueChange={(time) => time && setEnd(dayOf(when.end), time)} />}
        </span>
      </div>
      {when.kind === "timed" && zoned && (
        <div className={row}>
          <span className={label}>{t.zone}</span>
          {canZone ? <ZonePicker label={t.zone} value={when.tz} onChange={(tz) => set({ when: { ...when, tz } })} /> : <span className="px-2">{cityOf(when.tz)}</span>}
        </div>
      )}
      <label className={`${row} cursor-pointer`}>
        <span className={label}>{t.allDay}</span>
        <Toggle
          checked={allDay}
          onChange={() => {
            if (!allDay) setTimed({ when, reminders: edit.reminders })
            const next = toggleAllDay(when, timed?.when)
            set({ when: next, reminders: next === timed?.when ? timed.reminders : untouched ? defaults(edit.calendarId, !allDay) : adapt(edit.reminders, !allDay) })
          }}
        />
      </label>
      {edit.task ? (
        <div className={row}>
          <span className={label}>{t.due}</span>
          <DueField due={edit.task.due} today={dayOf(when.start)} onChange={(due) => set({ task: { ...edit.task!, due } })} />
        </div>
      ) : <div className={row}>
        <span className={label}>{t.repeat}</span>
        <Choice
          label={t.repeat}
          value={edit.rule ?? "never"}
          items={[{ value: "never", label: t.noRepeat }, ...rules.map((rule) => ({ value: rule, label: describeRule(rule, anchor, zoneOf(when)) })), { value: "custom", label: t.custom }]}
          onChange={(next) => (next === "custom" ? setRepeating(true) : setRule(next === "never" ? null : next))}
        />
      </div>}
      <Reminders reminders={edit.reminders} allDay={when.kind === "allDay"} onChange={(reminders) => set({ reminders })} />
      <div className={row}>
        <span className={label}>{t.calendar}</span>
        <Choice
          label={t.calendar}
          value={edit.calendarId}
          items={calendars.filter((calendar) => !announced || calendar.id === edit.calendarId).map((calendar) => ({ value: calendar.id, label: nameOf(calendar), mark: <Swatch color={calendar.color} /> }))}
          onChange={(calendarId) => set({ ...moveTo(calendarId), call: edit.call && makesCalls(edit.call, calendars.find((one) => one.id === calendarId)!) ? edit.call : null })}
        />
      </div>
      {!edit.task && (
        <div role="group" aria-label={t.guests} className={`${row} items-start`}>
          <span className={`${label} pt-1.5`}>{t.guests}</span>
          {connection || unsent ? (
            <GuestField guests={edit.guests} account={connection?.account} contacts={contacts} text={guestText} onText={(text) => {
              setGuestText(text)
              setNoAddress(false)
            }} onChange={(guests) => set({ guests })} onStuck={() => setNoAddress(true)} />
          ) : <span className="px-2 py-1.5 text-mute">{connections.length ? t.guestsNeedCalendar : t.guestsNeedConnection}</span>}
        </div>
      )}
      <div className={`${row} min-h-7.5`}>
        <span className={label}>{t.color}</span>
        <ColorPicker canClear value={edit.color} onChange={(color) => set({ color })} />
      </div>
      <div className={row}>
        <span className={label}>{t.showAs}</span>
        <span className="flex gap-1.5">
          <Choice label={t.showAs} value={edit.free ? "free" : "busy"} items={[{ value: "busy", label: t.busy }, { value: "free", label: t.free }]} onChange={(next) => set({ free: next === "free" })} />
          <Choice label={t.visibility} value={edit.private ? "private" : "normal"} items={[{ value: "normal", label: t.normal }, { value: "private", label: t.private }]} onChange={(next) => set({ private: next === "private" })} />
        </span>
      </div>
      {edit.call ? (
        <div role="group" aria-label={t.location} className={row}>
          <span className={label}>{t.location}</span>
          <span className="flex items-center gap-1.5">
            <span className="field flex h-auto min-h-8 items-center gap-2 py-1"><Sign name={signOfService(edit.call)} /><span className="min-w-0">{t.services[edit.call]} <span className="text-mute">{t.callComes}</span></span></span>
            {!original && <button type="button" aria-label={t.removeCall} title={t.removeCall} onClick={() => set({ call: null })} className="icon-button"><Icon name="close" /></button>}
          </span>
        </div>
      ) : <div className={`${row} items-start`}>
        <label htmlFor={locationId} className={`${label} pt-1.5`}>{t.location}</label>
        <span className="flex flex-wrap gap-1.5">
          <input id={locationId} value={edit.location} maxLength={1000} onChange={(event) => set({ location: event.target.value })} className="field" />
          {place && <button type="button" aria-label={t.showOnMap} title={t.showOnMap} onClick={() => showOnMap(place)} className="icon-button"><Icon name="pin" /></button>}
          {calls.map((call) => (
            <button key={call} type="button" aria-label={t.addCall(t.services[call])} onClick={() => set({ ...moveTo(homeOf(call)!.id), call })} className="button bg-side px-2"><Sign name={signOfService(call)} /> {t.services[call]}</button>
          ))}
        </span>
      </div>}
      <label className={`${row} items-start`}>
        <span className={`${label} pt-1.5`}>{t.notes}</span>
        <textarea value={edit.notes} rows={3} maxLength={20_000} readOnly={notesFixed} title={notesFixed ? t.notesFixed : undefined} onChange={(event) => set({ notes: event.target.value })} className="field h-auto resize-none py-1.5" />
      </label>
      {notesFixed && <p className="text-mute">{t.notesFixed}</p>}
      {announced && <p className="text-mute">{t.guestsStay}</p>}
      {(early || unsent || noAddress || error) && <p role="alert" className="text-danger">{early ? t.endBeforeStart : unsent ? t.guestsNeedCalendar : noAddress ? t.noAddress(guestText.trim()) : error}</p>}
      <div className="mt-1 flex items-center justify-end gap-1.5 phone:sticky phone:top-0 phone:z-10 phone:order-first phone:-mx-4 phone:mt-0 phone:border-b phone:border-line phone:bg-paper phone:px-2 phone:py-2">
        {!isNew && (
          <button type="button" onClick={onDelete} className="button mr-auto -ml-2 px-2 text-danger phone:mr-0 phone:ml-0">
            <Icon name="trash" /> {t.delete}
          </button>
        )}
        <button type="button" onClick={onCancel} className="button phone:order-first phone:mr-auto">{t.cancel}</button>
        {/* Leaving a field can add a row, so the button must not move between press and release. */}
        <button type="submit" onMouseDown={(event) => event.preventDefault()} onClick={(event) => flushSync(() => event.currentTarget.focus())} disabled={early || unsent} className="button primary">{isNew ? t.create : t.save}</button>
      </div>
    </form>
    {/* Outside the form, or Enter in it would save the event. */}
    <RepeatDialog
      open={repeating}
      rule={edit.rule}
      anchor={anchor}
      zone={zoneOf(when)}
      onClose={() => setRepeating(false)}
      onDone={(rule) => {
        setRepeating(false)
        setRule(rule)
      }}
    />
    </>
  )
}
