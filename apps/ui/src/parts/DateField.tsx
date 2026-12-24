import { DateInput } from "@ui-sdk/react/date-input"
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover"
import { useState } from "react"
import { locale, t } from "../i18n"
import { Icon } from "./icons"
import { MonthPicker } from "./MonthPicker"

type Props = { label: string; value: string; disabled?: boolean; onChange: (day: string) => void }

/** Type a date, or pick it from a month. */
export function DateField({ label, value, disabled, onChange }: Props) {
  const [open, setOpen] = useState(false)
  return (
    <span className="date-field">
      <DateInput aria-label={label} locale={locale} disabled={disabled} className="flex items-center pl-1.5" value={value} onValueChange={(day) => day && onChange(day)} />
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger disabled={disabled} aria-label={t.pickDate(label)} title={t.pickDate(label)} className="grid h-7.5 w-7 phone:h-10 phone:w-9 place-items-center rounded-r-[7px] text-mute hover:text-ink">
          <Icon name="calendar" />
        </PopoverTrigger>
        <PopoverContent side="bottom" align="end" sideOffset={6} collisionPadding={12} className="popup z-50 w-62 p-3 phone:w-76">
          <PopoverTitle className="sr-only">{label}</PopoverTitle>
          <MonthPicker
            marked
            day={value}
            onDay={(day) => {
              setOpen(false)
              onChange(day)
            }}
          />
        </PopoverContent>
      </Popover>
    </span>
  )
}
