import { Select, SelectContent, SelectItem, SelectItemIndicator, SelectTrigger, SelectValue } from "@ui-sdk/react/select"
import type { ReactNode } from "react"
import { Icon } from "./icons"

type Props = {
  label: string
  value: string
  items: { value: string; label: string; mark?: ReactNode }[]
  disabled?: boolean
  onChange: (value: string) => void
}

export function Choice({ label, value, items, disabled, onChange }: Props) {
  return (
    <Select items={items.map(({ value, label }) => ({ value, label }))} value={value} disabled={disabled} onValueChange={(next) => next && onChange(next as string)}>
      <SelectTrigger aria-label={label} className="field gap-2 text-left">
        {items.find((item) => item.value === value)?.mark}
        <SelectValue className="flex-1 truncate" />
        <Icon name="down" />
      </SelectTrigger>
      <SelectContent className="popup z-30 max-h-72 min-w-(--anchor-width) overflow-auto p-1">
        {items.map((item) => (
          <SelectItem key={item.value} value={item.value} className="flex h-7.5 cursor-pointer phone:h-11 items-center gap-2 rounded-[7px] px-2 outline-0 data-highlighted:bg-hover">
            {item.mark}
            <span className="flex-1">{item.label}</span>
            <SelectItemIndicator><Icon name="check" /></SelectItemIndicator>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

export const Swatch = ({ color, off }: { color: string; off?: boolean }) => (
  <span data-color={color} className={`size-3.5 shrink-0 rounded-[4px] border-[1.6px] border-(--tone) ${off ? "" : "bg-(--tone)"}`} />
)
