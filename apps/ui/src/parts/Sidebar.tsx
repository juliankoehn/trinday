import { Calendar as MiniMonth, CalendarDay, CalendarGrid, CalendarHeading, CalendarNext, CalendarPrevious, CalendarWeekday, CalendarWeekdays, CalendarWeeks } from "@ui-sdk/react/calendar"
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover"
import { type FormEvent, useEffect, useState } from "react"
import type { Calendar } from "../api"
import { firstDay, locale, t } from "../i18n"
import { Swatch } from "./Choice"
import { Icon } from "./icons"

const COLORS = Object.keys(t.colors) as (keyof typeof t.colors)[]

type FormProps = { calendar?: Calendar; canDelete?: boolean; onSave: (name: string, color: string) => void; onDelete?: () => void }

function CalendarForm({ calendar, canDelete, onSave, onDelete }: FormProps) {
  const [name, setName] = useState(calendar?.name ?? "")
  const [color, setColor] = useState(calendar?.color ?? "green")
  function submit(event: FormEvent) {
    event.preventDefault()
    if (name.trim()) onSave(name.trim(), color)
  }
  return (
    <form onSubmit={submit} className="flex w-56 flex-col gap-3">
      <PopoverTitle className="font-semibold">{calendar ? t.renameCalendar : t.newCalendar}</PopoverTitle>
      <input aria-label={t.name} placeholder={t.name} value={name} maxLength={100} onChange={(event) => setName(event.target.value)} className="field" />
      <fieldset className="flex justify-between">
        <legend className="sr-only">{t.color}</legend>
        {COLORS.map((value) => (
          <label key={value} title={t.colors[value]} data-color={value} className="grid size-6 cursor-pointer place-items-center rounded-full bg-(--tone) text-paper has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-ink">
            <input type="radio" name="color" value={value} aria-label={t.colors[value]} checked={color === value} onChange={() => setColor(value)} className="sr-only" />
            {color === value && <Icon name="check" />}
          </label>
        ))}
      </fieldset>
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
  empty: boolean
  onDay: (day: string) => void
  onSave: (calendar: Calendar) => void
  onDelete: (calendar: Calendar) => void
}

export function Sidebar({ day, days, calendars, empty, onDay, onSave, onDelete }: Props) {
  const [month, setMonth] = useState(day.slice(0, 7))
  useEffect(() => setMonth(day.slice(0, 7)), [day])
  const [open, setOpen] = useState<string>()
  const popup = (id: string) => ({ open: open === id, onOpenChange: (next: boolean) => setOpen(next ? id : undefined) })
  const save = (calendar: Calendar) => {
    setOpen(undefined)
    onSave(calendar)
  }

  return (
    <aside aria-label={t.sidebar} className="flex w-59 shrink-0 flex-col gap-6 overflow-auto border-r border-line bg-side px-3.5 py-3">
      <MiniMonth value={day} onValueChange={(value) => value && onDay(value as string)} month={month} onMonthChange={setMonth} locale={locale} weekStartsOn={firstDay % 7}>
        <div className="mb-1.5 flex h-7.5 items-center">
          <CalendarHeading className="flex-1 pl-1.5 font-semibold" />
          <CalendarPrevious aria-label={t.previousMonth} className="icon-button"><Icon name="left" /></CalendarPrevious>
          <CalendarNext aria-label={t.nextMonth} className="icon-button"><Icon name="right" /></CalendarNext>
        </div>
        <CalendarGrid className="w-full table-fixed border-collapse text-center text-xs">
          <CalendarWeekdays>{(index) => <CalendarWeekday index={index} className="pb-1 font-medium text-mute" />}</CalendarWeekdays>
          <CalendarWeeks>
            {(cell) => (
              <CalendarDay value={cell.date} data-shown={days.includes(cell.date) ? "" : undefined} className="group/day cursor-pointer rounded-full p-0 data-outside:text-mute">
                <span className="mx-auto grid size-6.5 place-items-center rounded-full group-hover/day:bg-hover group-data-shown/day:bg-hover group-data-today/day:bg-accent group-data-today/day:font-bold group-data-today/day:text-on-accent">
                  {Number(cell.date.slice(8))}
                </span>
              </CalendarDay>
            )}
          </CalendarWeeks>
        </CalendarGrid>
      </MiniMonth>

      <section aria-label={t.calendars}>
        <div className="mb-1 flex items-center">
          <h2 className="flex-1 pl-1.5 font-semibold">{t.calendars}</h2>
          <Popover {...popup("new")}>
            <PopoverTrigger aria-label={t.addCalendar} className="icon-button"><Icon name="plus" /></PopoverTrigger>
            <PopoverContent side="right" align="start" className="popup p-3.5">
              <CalendarForm onSave={(name, color) => save({ id: crypto.randomUUID(), name, color, visible: true, version: 0 })} />
            </PopoverContent>
          </Popover>
        </div>
        <ul>
          {calendars.map((calendar) => (
            <li key={calendar.id} className="group flex items-center rounded-[7px] hover:bg-hover">
              <button
                type="button"
                aria-pressed={calendar.visible}
                onClick={() => onSave({ ...calendar, visible: !calendar.visible })}
                className={`flex h-7.5 min-w-0 flex-1 items-center gap-2.5 rounded-[7px] px-1.5 ${calendar.visible ? "" : "text-mute"}`}
              >
                <Swatch color={calendar.color} off={!calendar.visible} />
                <span className="truncate">{calendar.name}</span>
              </button>
              <Popover {...popup(calendar.id)}>
                <PopoverTrigger aria-label={t.editCalendar(calendar.name)} className="icon-button opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-open:opacity-100">
                  <Icon name="more" />
                </PopoverTrigger>
                <PopoverContent side="right" align="start" className="popup p-3.5">
                  <CalendarForm
                    calendar={calendar}
                    canDelete={calendars.length > 1}
                    onSave={(name, color) => save({ ...calendar, name, color })}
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
      </section>
      {empty && <p className="px-1.5 leading-relaxed text-mute">{t.hint}</p>}
    </aside>
  )
}
