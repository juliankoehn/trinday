import { useMemo } from "react"
import { t } from "../i18n"
import { cityOf, offsetOf, zones } from "../zones"
import { Picker } from "./Picker"

type Props = { label: string; value: string | null; placeholder?: string; without?: string[]; /** Offsets change with the seasons. Without it they are those of now. */ at?: string; onChange: (zone: string) => void }

export function ZonePicker({ label, value, placeholder, without = [], at, onChange }: Props) {
  const items = useMemo(
    () => [...new Set([...(value ? [value] : []), ...zones])].filter((zone) => !without.includes(zone)).sort((a, b) => cityOf(a).localeCompare(cityOf(b)))
      .map((zone) => ({ value: zone, label: cityOf(zone), hint: offsetOf(zone, at), keywords: [zone, offsetOf(zone, at)] })),
    [value, without, at],
  )
  return <Picker label={label} text={value ? `${cityOf(value)} (${offsetOf(value, at)})` : placeholder} search={t.searchZone} value={value} items={items} onChange={onChange} />
}
