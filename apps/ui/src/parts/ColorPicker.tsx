import { useId } from "react"
import { t } from "../i18n"
import { Icon } from "./icons"

export const COLORS = Object.keys(t.colors) as (keyof typeof t.colors)[]
type Props = { value: string | null; onChange: (color: string | null) => void } & ({ canClear: true } | { canClear?: false })

/** `null` stands for the colour of the calendar. */
export function ColorPicker({ value, onChange, canClear }: Props) {
  const name = useId()
  const dot = "grid size-5.5 cursor-pointer place-items-center rounded-full has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-ink"
  return (
    <fieldset className="flex justify-between gap-1">
      <legend className="sr-only">{t.color}</legend>
      {canClear && (
        <label title={t.calendarColor} className={`${dot} border border-edge text-ink`}>
          <input type="radio" name={name} aria-label={t.calendarColor} checked={value === null} onChange={() => onChange(null)} className="sr-only" />
          {value === null && <Icon name="check" />}
        </label>
      )}
      {COLORS.map((color) => (
        <label key={color} title={t.colors[color]} data-color={color} className={`${dot} bg-(--tone) text-paper`}>
          <input type="radio" name={name} aria-label={t.colors[color]} checked={value === color} onChange={() => onChange(color)} className="sr-only" />
          {value === color && <Icon name="check" />}
        </label>
      ))}
    </fieldset>
  )
}
