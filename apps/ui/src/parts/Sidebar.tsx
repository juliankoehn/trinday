import { nameOf } from "../catalog"
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover"
import { type FormEvent, useState } from "react"
import type { Calendar, Connection } from "../api"
import { isOwn } from "../connections"
import type { Occurrence } from "../core"
import { describeTime } from "../grid/label"
import { t } from "../i18n"
import { usePhone } from "../phone"
import { ALL_DAY, describeMinutes, tidy, TIMED } from "../reminders"
import { Sign, signOfProvider } from "./brands"
import { Choice, Swatch } from "./Choice"
import { ColorPicker } from "./ColorPicker"
import { Icon } from "./icons"
import { MonthPicker } from "./MonthPicker"

const SETS = [1, 2, 3, 4, 5, 6, 7, 8, 9]
export const inSet = (calendar: Calendar, set: number) => set === 0 || (calendar.sets ?? []).includes(set)

type Options = Pick<Calendar, "name" | "color" | "reminders" | "allDayReminders" | "sets">
type FormProps = { calendar?: Calendar; canDelete?: boolean; onSave: (options: Options) => void; onDelete?: () => void }

const reminderOf = (reminders?: number[] | null) => (reminders ? String(reminders[0] ?? "none") : "usual")
const toReminders = (value: string) => (value === "usual" ? null : value === "none" ? [] : [Number(value)])

function ReminderChoice({ label, value, allDay, onChange }: { label: string; value?: number[] | null; allDay: boolean; onChange: (value: number[] | null) => void }) {
  return (
    <div className="grid grid-cols-[72px_1fr] items-center gap-2">
      <span className="text-mute">{allDay ? t.allDay : t.withTime}</span>
      <Choice
        label={label}
        value={reminderOf(value)}
        items={[{ value: "usual", label: t.asInSettings }, { value: "none", label: t.noReminder }, ...tidy([...(allDay ? ALL_DAY : TIMED), ...(value?.slice(0, 1) ?? [])]).map((minutes) => ({ value: String(minutes), label: describeMinutes(minutes, allDay) }))]}
        onChange={(next) => onChange(toReminders(next))}
      />
    </div>
  )
}

function CalendarForm({ calendar, canDelete, onSave, onDelete }: FormProps) {
  const [name, setName] = useState(calendar?.name ?? "")
  const [color, setColor] = useState(calendar?.color ?? "green")
  const [reminders, setReminders] = useState(calendar?.reminders ?? null)
  const [allDayReminders, setAllDayReminders] = useState(calendar?.allDayReminders ?? null)
  const [sets, setSets] = useState(calendar?.sets ?? [])
  function submit(event: FormEvent) {
    event.preventDefault()
    if (name.trim()) onSave({ name: name.trim(), color, reminders, allDayReminders, sets })
  }
  return (
    <form onSubmit={submit} className="flex w-70 flex-col gap-3" data-editor="">
      <PopoverTitle className="font-semibold">{calendar ? t.renameCalendar : t.newCalendar}</PopoverTitle>
      {calendar && !isOwn(calendar) && <p className="-mt-1.5 text-mute">{t.onlyHere}</p>}
      <input aria-label={t.name} placeholder={t.name} value={name} maxLength={100} onChange={(event) => setName(event.target.value)} className="field" />
      <ColorPicker value={color} onChange={(next) => next && setColor(next)} />
      <div role="group" aria-label={t.calendarReminders} className="flex flex-col gap-1.5">
        <span className="font-medium">{t.calendarReminders}</span>
        <ReminderChoice label={`${t.reminder}, ${t.withTime}`} allDay={false} value={reminders} onChange={setReminders} />
        <ReminderChoice label={`${t.reminder}, ${t.allDay}`} allDay value={allDayReminders} onChange={setAllDayReminders} />
      </div>
      <div role="group" aria-label={t.sets}>
        <span className="font-medium">{t.sets}</span>
        <p className="mb-1.5 text-mute">{t.setsText}</p>
        <div className="flex justify-between">
          {SETS.map((set) => (
            <button key={set} type="button" aria-label={t.set(set)} aria-pressed={sets.includes(set)} onClick={() => setSets(sets.includes(set) ? sets.filter((other) => other !== set) : [...sets, set].sort())} className="size-7 phone:size-8 rounded-[7px] bg-side font-medium hover:bg-hover aria-pressed:bg-ink aria-pressed:text-paper">{set}</button>
          ))}
        </div>
      </div>
      <div className="flex justify-end">
        {canDelete && (
          <button type="button" onClick={onDelete} className="button mr-auto -ml-2 px-2 text-danger"><Icon name="trash" /> {t.delete}</button>
        )}
        <button type="submit" disabled={!name.trim()} className="button primary">{calendar ? t.save : t.create}</button>
      </div>
    </form>
  )
}

type Props = {
  day: string
  days: string[]
  calendars: Calendar[]
  connections: Connection[]
  empty: boolean
  /** Those without an answer. */
  invitations: Occurrence[]
  onInvitation: (invitation: Occurrence) => void
  /** One calendar for each country. */
  holidays: Calendar[]
  onHolidays: (calendar: Calendar) => void
  /** Leads to the choice of countries. */
  onPlace: () => void
  onDay: (day: string) => void
  onSet: (set: number) => void
  onSave: (calendar: Calendar) => void
  onDelete: (calendar: Calendar) => void
  /** Leads to the integrations, or to the page of one. */
  onConnections: (id?: string) => void
}

export function Sidebar({ day, days, calendars, connections, empty, invitations, onInvitation, holidays, onHolidays, onPlace, onDay, onSet, onSave, onDelete, onConnections }: Props) {
  const phone = usePhone()
  const [open, setOpen] = useState<string>()
  const popup = (id: string) => ({ open: open === id, onOpenChange: (next: boolean) => setOpen(next ? id : undefined) })
  const used = SETS.filter((set) => calendars.some((calendar) => calendar.sets?.includes(set)))
  const save = (calendar: Calendar) => {
    setOpen(undefined)
    onSave(calendar)
  }

  const own = calendars.filter(isOwn)
  const list = (calendars: Calendar[]) => (
    <ul>
      {calendars.map((calendar) => (
        <li key={calendar.id} className="group flex items-center rounded-[7px] hover:bg-hover">
          <button
            type="button"
            aria-pressed={calendar.visible}
            aria-label={[calendar.name, calendar.shared && t.shared, calendar.readOnly && t.readOnly].filter(Boolean).join(", ")}
            onClick={() => onSave({ ...calendar, visible: !calendar.visible })}
            className={`flex h-7.5 phone:h-10 min-w-0 flex-1 items-center gap-2.5 rounded-[7px] px-1.5 ${calendar.visible ? "" : "text-mute"}`}
          >
            <Swatch color={calendar.color} off={!calendar.visible} />
            <span className="truncate">{calendar.name}</span>
            {calendar.shared && <span title={t.shared} className="text-mute"><Icon name="people" /></span>}
            {calendar.readOnly && <span title={t.readOnly} className="text-mute"><Icon name="lock" /></span>}
          </button>
          <Popover {...popup(calendar.id)}>
            <PopoverTrigger aria-label={t.editCalendar(calendar.name)} className="icon-button opacity-0 phone:opacity-100 group-hover:opacity-100 focus-visible:opacity-100 data-open:opacity-100">
              <Icon name="more" />
            </PopoverTrigger>
            <PopoverContent side="right" align="start" className="popup p-3.5">
              <CalendarForm
                calendar={calendar}
                canDelete={isOwn(calendar) && own.length > 1}
                onSave={(options) => save({ ...calendar, ...options })}
                onDelete={() => {
                  setOpen(undefined)
                  onDelete(calendar)
                }}
              />
            </PopoverContent>
          </Popover>
        </li>
      ))}
    </ul>
  )

  return (
    <aside aria-label={t.sidebar} className="flex w-59 shrink-0 flex-col gap-6 overflow-auto border-r border-line bg-side px-3.5 py-3 phone:min-h-0 phone:w-full phone:flex-1 phone:border-r-0">
      <MonthPicker day={day} days={days} onDay={onDay} />

      {invitations.length > 0 && (
        <section aria-label={t.invitations}>
          <h2 className="mb-1 pl-1.5 font-semibold">{t.invitations} <span className="font-normal text-mute">{invitations.length}</span></h2>
          <ul className="max-h-48 overflow-y-auto">
            {invitations.map((invitation) => (
              <li key={invitation.eventId}>
                <button type="button" onClick={() => onInvitation(invitation)} className="w-full rounded-[7px] px-1.5 py-1 text-left hover:bg-hover">
                  <span className="block truncate font-medium">{invitation.title || t.untitled}</span>
                  <span className="block truncate text-mute">{describeTime(invitation)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section aria-label={t.calendars}>
        <div className="mb-1 flex items-center">
          <h2 className="flex-1 pl-1.5 font-semibold">{t.calendars}</h2>
          <Popover {...popup("new")}>
            <PopoverTrigger aria-label={t.addCalendar} className="icon-button"><Icon name="plus" /></PopoverTrigger>
            <PopoverContent side="right" align="start" className="popup p-3.5">
              <CalendarForm onSave={(options) => save({ id: crypto.randomUUID(), visible: true, version: 0, ...options })} />
            </PopoverContent>
          </Popover>
        </div>
        {used.length > 0 && (
          <div role="group" aria-label={t.sets} className="mb-1.5 flex gap-1 px-1.5">
            {[0, ...used].map((set) => (
              <button
                key={set} type="button" aria-pressed={calendars.every((calendar) => calendar.visible === inSet(calendar, set))} aria-label={set ? t.set(set) : t.allCalendars}
                title={`${calendars.filter((calendar) => inSet(calendar, set)).map((calendar) => calendar.name).join(", ")} (${set})`} onClick={() => onSet(set)}
                className="h-6 min-w-6 phone:h-9 phone:min-w-9 rounded-md px-1.5 text-xs font-medium text-mute hover:bg-hover aria-pressed:bg-hover aria-pressed:text-ink"
              >{set || t.all}</button>
            ))}
          </div>
        )}
        {list(own)}
      </section>
      {connections.map((connection) => (
        <section key={connection.id} aria-label={`${nameOf(connection.provider)}, ${connection.account}`} className="-mt-3">
          <div className="mb-1 flex items-center">
            <h2 title={connection.account} className="flex min-w-0 flex-1 items-center gap-2 pl-1.5 font-semibold"><Sign name={signOfProvider(connection.provider)} /><span className="truncate">{nameOf(connection.provider)}</span></h2>
            {(connection.state === "signIn" || connection.refused.length > 0) && <button type="button" onClick={() => onConnections(connection.provider)} className="button px-1.5 text-danger">{connection.state === "signIn" ? t.signInNeeded : t.issues(connection.refused.length)}</button>}
          </div>
          {connection.state === "new" && <p className="px-1.5 text-mute">{t.connectionStates.new}</p>}
          {list(calendars.filter((calendar) => calendar.connection === connection.id))}
        </section>
      ))}
      <section aria-label={t.holidays} className="-mt-3">
        <div className="mb-1 flex items-center">
          <h2 className="flex-1 pl-1.5 font-semibold">{t.holidays}</h2>
          <button type="button" aria-label={t.chooseHolidays} title={t.chooseHolidays} onClick={onPlace} className="icon-button"><Icon name="settings" /></button>
        </div>
        <ul>
          {holidays.map((calendar) => (
            <li key={calendar.id}>
              <button type="button" aria-label={t.holidaysIn(calendar.name)} aria-pressed={calendar.visible} onClick={() => onHolidays(calendar)} className="flex h-7.5 phone:h-10 w-full items-center gap-2.5 rounded-[7px] px-1.5 text-left hover:bg-hover">
                <Swatch color={calendar.color} off={!calendar.visible} />
                <span className={`flex-1 truncate ${calendar.visible ? "" : "text-mute"}`}>{calendar.name}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>
      {!connections.length && <button type="button" onClick={() => onConnections()} className="button -mt-3 self-start px-1.5 font-medium text-mute"><Icon name="cloud" /> {t.connectCalendar}</button>}
      {empty && <p className="px-1.5 leading-relaxed text-mute">{phone ? t.hintTouch : t.hint}</p>}
    </aside>
  )
}
