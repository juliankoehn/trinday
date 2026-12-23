import { Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxItemIndicator, ComboboxList, ComboboxTrigger, ComboboxValue } from "@ui-sdk/react/combobox"
import { useMemo, useState } from "react"
import { t } from "../i18n"
import { cityOf, offsetOf, zones } from "../zones"
import { Icon } from "./icons"

type Props = { label: string; value: string | null; placeholder?: string; without?: string[]; onChange: (zone: string) => void }

export function ZonePicker({ label, value, placeholder, without = [], onChange }: Props) {
  const [button, setButton] = useState<HTMLButtonElement | null>(null)
  const [query, setQuery] = useState("")
  const [open, setOpen] = useState(false)
  const all = useMemo(() => [...new Set([...(value ? [value] : []), ...zones])].filter((zone) => !without.includes(zone)).sort((a, b) => cityOf(a).localeCompare(cityOf(b))), [value, without])
  return (
    <Combobox
      value={value}
      onValueChange={(zone) => zone && onChange(zone as string)}
      itemToLabel={(zone) => cityOf(zone as string)}
      query={query}
      onQueryChange={setQuery}
      open={open}
      onOpenChange={(next) => {
        if (next) setQuery("")
        setOpen(next)
      }}
      onOpenChangeComplete={(next) => !next && button?.focus()}
    >
      <ComboboxTrigger ref={setButton} aria-label={label} className="field gap-2 text-left">
        <span className="flex-1 truncate">
          <ComboboxValue>{(state) => (value ? `${cityOf(value)} (${offsetOf(value)})` : (placeholder ?? state.label))}</ComboboxValue>
        </span>
        <Icon name="down" />
      </ComboboxTrigger>
      <ComboboxContent anchor={button} sideOffset={4} className="popup z-50 flex w-72 flex-col overflow-hidden">
        <div className="flex items-center gap-2 border-b border-line px-3">
          <Icon name="search" />
          <ComboboxInput autoFocus aria-label={t.searchZone} placeholder={t.searchZone} className="h-9 min-w-0 flex-1 bg-transparent outline-0" />
        </div>
        <ComboboxEmpty className="p-4 text-center text-mute empty:hidden">{t.nothingFound}</ComboboxEmpty>
        <ComboboxList className="max-h-64 overflow-y-auto p-1 empty:hidden">
          {open && all.map((zone) => (
            <ComboboxItem key={zone} value={zone} label={cityOf(zone)} keywords={[zone, offsetOf(zone)]} className="flex h-7.5 cursor-pointer items-center gap-2 rounded-[7px] px-2 outline-0 data-highlighted:bg-hover">
              <span className="flex-1 truncate">{cityOf(zone)}</span>
              <span className="text-mute">{offsetOf(zone)}</span>
              <ComboboxItemIndicator><Icon name="check" /></ComboboxItemIndicator>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
