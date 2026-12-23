import { Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxItemIndicator, ComboboxList, ComboboxTrigger } from "@ui-sdk/react/combobox"
import { useState } from "react"
import { t } from "../i18n"
import { Icon } from "./icons"

export type PickerItem = { value: string; label: string; hint?: string; keywords?: string[] }
type Props = { label: string; /** Shown on the button; the label if missing. */ text?: string; search: string; value: string | null; items: PickerItem[]; onChange: (value: string) => void }

/** A long list to search in. */
export function Picker({ label, text, search, value, items, onChange }: Props) {
  const [button, setButton] = useState<HTMLButtonElement | null>(null)
  const [query, setQuery] = useState("")
  const [open, setOpen] = useState(false)
  return (
    <Combobox
      value={value}
      onValueChange={(next) => next && onChange(next as string)}
      itemToLabel={(next) => items.find((item) => item.value === next)?.label ?? ""}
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
        <span className="flex-1 truncate">{text ?? label}</span>
        <Icon name="down" />
      </ComboboxTrigger>
      <ComboboxContent anchor={button} sideOffset={4} className="popup z-50 flex w-72 flex-col overflow-hidden">
        <div className="flex items-center gap-2 border-b border-line px-3">
          <Icon name="search" />
          <ComboboxInput autoFocus aria-label={search} placeholder={search} className="h-9 min-w-0 flex-1 bg-transparent outline-0" />
        </div>
        <ComboboxEmpty className="p-4 text-center text-mute empty:hidden">{t.nothingFound}</ComboboxEmpty>
        <ComboboxList className="max-h-64 overflow-y-auto p-1 empty:hidden">
          {open && items.map((item) => (
            <ComboboxItem key={item.value} value={item.value} label={item.label} keywords={item.keywords} className="flex h-7.5 cursor-pointer items-center gap-2 rounded-[7px] px-2 outline-0 data-highlighted:bg-hover">
              <span className="flex-1 truncate">{item.label}</span>
              {item.hint && <span className="text-mute">{item.hint}</span>}
              <ComboboxItemIndicator><Icon name="check" /></ComboboxItemIndicator>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
