import { Calendar as Month, CalendarDay, CalendarGrid, CalendarHeading, CalendarNext, CalendarPrevious, CalendarWeekday, CalendarWeekdays, CalendarWeeks } from "@ui-sdk/react/calendar"
import { useEffect, useState } from "react"
import { firstDay, locale, t } from "../i18n"
import { Icon } from "./icons"

type Props = { day: string; days?: string[]; marked?: boolean; onDay: (day: string) => void }

/** A small month to pick a day from. `days` get a background, `marked` fills the chosen day. */
export function MonthPicker({ day, days = [], marked, onDay }: Props) {
  const [month, setMonth] = useState(day.slice(0, 7))
  useEffect(() => setMonth(day.slice(0, 7)), [day])
  return (
    <Month value={day} onValueChange={(value) => value && onDay(value as string)} month={month} onMonthChange={setMonth} locale={locale} weekStartsOn={firstDay % 7}>
      <div className="mb-1.5 flex h-7.5 items-center phone:h-10">
        <CalendarHeading className="flex-1 pl-1.5 font-semibold" />
        <CalendarPrevious aria-label={t.previousMonth} className="icon-button"><Icon name="left" /></CalendarPrevious>
        <CalendarNext aria-label={t.nextMonth} className="icon-button"><Icon name="right" /></CalendarNext>
      </div>
      <CalendarGrid className="w-full table-fixed border-collapse text-center text-xs">
        <CalendarWeekdays>{(index) => <CalendarWeekday index={index} className="pb-1 font-medium text-mute" />}</CalendarWeekdays>
        <CalendarWeeks>
          {(cell) => (
            <CalendarDay value={cell.date} data-shown={days.includes(cell.date) ? "" : undefined} data-marked={marked && cell.date === day ? "" : undefined} className="group/day cursor-pointer rounded-full p-0 data-outside:text-mute">
              <span className="mx-auto grid size-6.5 phone:size-9 phone:text-sm place-items-center rounded-full group-hover/day:bg-hover group-data-shown/day:bg-hover group-data-today/day:font-bold group-data-today/day:text-accent group-data-today/day:not-group-data-marked/day:bg-accent group-data-today/day:not-group-data-marked/day:text-on-accent group-data-marked/day:bg-ink group-data-marked/day:text-paper">
                {Number(cell.date.slice(8))}
              </span>
            </CalendarDay>
          )}
        </CalendarWeeks>
      </CalendarGrid>
    </Month>
  )
}
