import { DateInput } from "@ui-sdk/react/date-input"
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog"
import { NumberInput, NumberInputControl, NumberInputDecrement, NumberInputGroup, NumberInputIncrement } from "@ui-sdk/react/number-input"
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio"
import { Toggle, ToggleGroup } from "@ui-sdk/react/toggle"
import { useState } from "react"
import { addMonths } from "../dates"
import { firstDay, locale, t } from "../i18n"
import { type End, monthlyName, nthOf, parseRule, type Repeat, type Unit, WEEKDAYS, type Weekday, weekdayName, weekdayOf, writeRule } from "../rule"
import { Choice } from "./Choice"

const order = WEEKDAYS.map((_, i) => WEEKDAYS[(i + firstDay - 1) % 7])

function Count({ label, value, disabled, onChange }: { label: string; value: number | null; disabled?: boolean; onChange: (value: number | null) => void }) {
  return (
    <NumberInput value={value} min={1} max={999} disabled={disabled} onValueChange={onChange}>
      <NumberInputGroup className="flex h-7.5 items-center rounded-[7px] bg-side focus-within:bg-white focus-within:outline-2 focus-within:outline-ink data-disabled:opacity-45">
        <NumberInputDecrement aria-label={t.less1(label)} className="grid size-7.5 place-items-center rounded-[7px] hover:bg-hover">−</NumberInputDecrement>
        <NumberInputControl aria-label={label} className="w-9 bg-transparent text-center outline-0" />
        <NumberInputIncrement aria-label={t.more1(label)} className="grid size-7.5 place-items-center rounded-[7px] hover:bg-hover">+</NumberInputIncrement>
      </NumberInputGroup>
    </NumberInput>
  )
}

type Props = { open: boolean; rule: string | null; anchor: string; onClose: () => void; onDone: (rule: string) => void }

export function RepeatDialog({ open, onClose, ...props }: Props) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-ink/20" />
      <DialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-92 p-5">
        <DialogTitle className="mb-4 text-[15px] font-semibold">{t.customRepeat}</DialogTitle>
        {open && <Form {...props} />}
      </DialogContent>
    </Dialog>
  )
}

function Form({ rule, anchor, onDone }: Pick<Props, "rule" | "anchor" | "onDone">) {
  const [repeat, setRepeat] = useState<Repeat>(() => (rule && parseRule(rule, anchor)) || { every: 1, unit: "WEEKLY", days: [weekdayOf(anchor)], end: { kind: "never" } })
  const { every, unit, days, nth, end } = repeat
  const [day, setDay] = useState(end.kind === "date" ? end.day : addMonths(anchor, 3))
  const [count, setCount] = useState<number | null>(end.kind === "count" ? end.count : 10)
  const [interval, setInterval] = useState<number | null>(every)
  const set = (part: Partial<Repeat>) => setRepeat({ ...repeat, ...part })

  const last: End = end.kind === "date" ? { kind: "date", day } : end.kind === "count" ? { kind: "count", count: count ?? 0 } : end
  const early = last.kind === "date" && last.day < anchor
  const valid = interval !== null && !early && (last.kind !== "count" || count !== null)
  const months = [undefined, ...nthOf(anchor)]
  if (nth && !months.some((option) => option?.n === nth.n && option.day === nth.day)) months.push(nth)

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-2">
        <span className="mr-1 text-mute">{t.repeatEvery}</span>
        <Count label={t.interval} value={interval} onChange={setInterval} />
        <span className="w-32">
          <Choice label={t.unit} value={unit} items={(["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] as const).map((value) => ({ value, label: t.units(interval ?? 1, value) }))} onChange={(next) => set({ unit: next as Unit })} />
        </span>
      </div>
      {unit === "WEEKLY" && (
        <ToggleGroup multiple aria-label={t.repeatOn} value={days} onValueChange={(next) => next.length && set({ days: next as Weekday[] })} className="flex justify-between">
          {order.map((name) => (
            <Toggle key={name} value={name} aria-label={weekdayName(name, "long")} className="grid size-9 cursor-pointer place-items-center rounded-full bg-side font-medium hover:bg-hover data-pressed:bg-ink data-pressed:text-white">
              {weekdayName(name, "short").slice(0, 2)}
            </Toggle>
          ))}
        </ToggleGroup>
      )}
      {unit === "MONTHLY" && (
        <Choice
          label={t.repeatOn}
          value={nth ? `${nth.n}${nth.day}` : "day"}
          items={months.map((option) => ({ value: option ? `${option.n}${option.day}` : "day", label: monthlyName(anchor, option) }))}
          onChange={(next) => set({ nth: months.find((option) => option && `${option.n}${option.day}` === next) })}
        />
      )}
      <RadioGroup aria-label={t.ends} value={end.kind} onValueChange={(kind) => kind && set({ end: { kind, day, count: count ?? 1 } as End })} className="flex flex-col gap-1.5">
        <span className="text-mute">{t.ends}</span>
        {(["never", "date", "count"] as const).map((kind) => (
          <div key={kind} className="flex h-7.5 items-center gap-2">
            <label className="flex w-24 cursor-pointer items-center gap-2">
              <Radio value={kind} className="grid size-4 place-items-center rounded-full border border-edge data-checked:border-ink data-checked:bg-ink">
                <RadioIndicator className="size-1.5 rounded-full bg-white" />
              </Radio>
              {t.endKinds[kind]}
            </label>
            {kind === "date" && <DateInput aria-label={t.endDay} locale={locale} className="segments data-disabled:opacity-45" disabled={end.kind !== "date"} value={day} onValueChange={(next) => next && setDay(next)} />}
            {kind === "count" && <><Count label={t.count} value={count} disabled={end.kind !== "count"} onChange={setCount} /> <span className="text-mute">{t.dates}</span></>}
          </div>
        ))}
      </RadioGroup>
      {early && <p role="alert" className="text-danger">{t.endBeforeStart}</p>}
      <div className="mt-1 flex justify-end gap-1.5">
        <DialogClose className="button">{t.cancel}</DialogClose>
        <button type="button" disabled={!valid} onClick={() => onDone(writeRule({ ...repeat, every: interval!, end: last }, anchor))} className="button primary">{t.done}</button>
      </div>
    </div>
  )
}
