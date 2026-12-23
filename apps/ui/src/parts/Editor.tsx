import { DateInput } from "@ui-sdk/react/date-input"
import { PopoverTitle } from "@ui-sdk/react/popover"
import { Switch, SwitchThumb } from "@ui-sdk/react/switch"
import { TimeInput } from "@ui-sdk/react/time-input"
import { type FormEvent, useState } from "react"
import type { Calendar } from "../api"
import { type Edit, viewTz, type When } from "../core"
import { addDays, addMonths, dayOf, daysBetween, minutesOf, timeAt } from "../dates"
import { locale, t } from "../i18n"
import { nameOf, RULES, type RuleName, untilOf, withUntil } from "../rule"
import { Choice, Swatch } from "./Choice"
import { Icon } from "./icons"

type Props = {
  edit: Edit
  isNew: boolean
  calendars: Calendar[]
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
  if (timed && dayOf(timed.start) === when.start && dayOf(timed.end) === lastDay(when)) return timed
  return { kind: "timed", start: `${when.start}T09:00`, end: `${lastDay(when)}T10:00`, tz: viewTz() }
}

const row = "grid grid-cols-[80px_1fr] items-center gap-2"
const label = "text-mute"

export function Editor({ edit, isNew, calendars, error, onChange, onSave, onCancel, onDelete }: Props) {
  const { when } = edit
  const [custom] = useState(() => (nameOf(edit.rule) === "custom" ? edit.rule : null))
  // Switching to all day and back brings the time back.
  const [timed, setTimed] = useState<When>()
  const name = nameOf(edit.rule)
  const until = untilOf(edit.rule)
  const start = when.start
  const early = endsBeforeStart(edit)
  const set = (part: Partial<Edit>) => onChange({ ...edit, ...part })
  const setEnd = (day: string, time: string) => set({ when: when.kind === "allDay" ? { ...when, end: addDays(day, 1) } : { ...when, end: `${day}T${time}` } })

  function submit(event: FormEvent) {
    event.preventDefault()
    if (!early) onSave()
  }
  function setRule(next: RuleName) {
    if (next === "custom") return set({ rule: custom })
    const rule = RULES[next]
    set({ rule: rule && withUntil(rule, until) })
  }

  return (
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
      <div role="group" aria-label={t.from} className={row}>
        <span className={label}>{t.from}</span>
        <span className="flex gap-1.5">
          <DateInput aria-label={t.startDate} locale={locale} className="segments" value={dayOf(start)} onValueChange={(day) => day && set({ when: withStart(when, day, start.slice(11)) })} />
          {when.kind === "timed" && <TimeInput aria-label={t.startTime} locale={locale} className="segments" value={start.slice(11)} onValueChange={(time) => time && set({ when: withStart(when, dayOf(start), time) })} />}
        </span>
      </div>
      <div role="group" aria-label={t.to} className={row}>
        <span className={label}>{t.to}</span>
        <span className="flex gap-1.5">
          <DateInput aria-label={t.endDate} locale={locale} className="segments" value={lastDay(when)} onValueChange={(day) => day && setEnd(day, when.end.slice(11))} />
          {when.kind === "timed" && <TimeInput aria-label={t.endTime} locale={locale} className="segments" value={when.end.slice(11)} onValueChange={(time) => time && setEnd(dayOf(when.end), time)} />}
        </span>
      </div>
      <label className={`${row} cursor-pointer`}>
        <span className={label}>{t.allDay}</span>
        <Switch
          checked={when.kind === "allDay"}
          onCheckedChange={() => {
            if (when.kind === "timed") setTimed(when)
            set({ when: toggleAllDay(when, timed) })
          }}
          className="flex h-5 w-8.5 items-center rounded-full bg-edge p-0.5 transition-colors data-checked:bg-ink"
        >
          <SwitchThumb className="size-4 rounded-full bg-white transition-transform data-checked:translate-x-3.5" />
        </Switch>
      </label>
      <div className={row}>
        <span className={label}>{t.repeat}</span>
        <Choice
          label={t.repeat}
          value={name}
          items={(Object.keys(t.rules) as RuleName[]).filter((rule) => rule !== "custom" || custom).map((rule) => ({ value: rule, label: t.rules[rule] }))}
          onChange={(next) => setRule(next as RuleName)}
        />
      </div>
      {edit.rule && !edit.rule.includes("COUNT=") && (
        <div className={row}>
          <span className={label}>{t.until}</span>
          <span className="flex gap-1.5">
            <Choice
              label={t.ends}
              value={until ? "date" : "never"}
              items={[{ value: "never", label: t.never }, { value: "date", label: t.onDate }]}
              onChange={(next) => set({ rule: withUntil(edit.rule!, next === "date" ? (until ?? addMonths(dayOf(start), 3)) : null) })}
            />
            {until && <DateInput aria-label={t.until} locale={locale} className="segments" value={until} onValueChange={(day) => day && set({ rule: withUntil(edit.rule!, day) })} />}
          </span>
        </div>
      )}
      <div className={row}>
        <span className={label}>{t.calendar}</span>
        <Choice
          label={t.calendar}
          value={edit.calendarId}
          items={calendars.map((calendar) => ({ value: calendar.id, label: calendar.name, mark: <Swatch color={calendar.color} /> }))}
          onChange={(calendarId) => set({ calendarId })}
        />
      </div>
      <label className={row}>
        <span className={label}>{t.location}</span>
        <input value={edit.location} maxLength={1000} onChange={(event) => set({ location: event.target.value })} className="field" />
      </label>
      <label className={`${row} items-start`}>
        <span className={`${label} pt-1.5`}>{t.notes}</span>
        <textarea value={edit.notes} rows={3} maxLength={20_000} onChange={(event) => set({ notes: event.target.value })} className="field h-auto resize-none py-1.5" />
      </label>
      {(early || error) && <p role="alert" className="text-danger">{early ? t.endBeforeStart : error}</p>}
      <div className="mt-1 flex items-center justify-end gap-1.5">
        {!isNew && (
          <button type="button" onClick={onDelete} className="button mr-auto -ml-2 px-2 text-danger">
            <Icon name="trash" /> {t.delete}
          </button>
        )}
        <button type="button" onClick={onCancel} className="button">{t.cancel}</button>
        <button type="submit" disabled={early} className="button primary">{isNew ? t.create : t.save}</button>
      </div>
    </form>
  )
}
