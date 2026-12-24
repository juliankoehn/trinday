import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog"
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio"
import { useState } from "react"
import type { Calendar } from "../api"
import { t } from "../i18n"
import type { State } from "../store"
import { Choice, Swatch } from "./Choice"
import { Icon } from "./icons"
import { Tick } from "./Tick"

/** Empty for a new one. */
export type Edited = { source?: string; target?: string; titled?: boolean }
type Shown = "busy" | "title"
type FormProps = {
  edited: Edited; state: State; online: boolean
  freeFor: (source: string) => Calendar[]
  accountOf: (calendar: Calendar) => string
  /** Without `shown` it ends. */
  onSave: (source: string, targets: string[], shown?: Shown) => Promise<void>
}
type Props = Omit<FormProps, "edited"> & { edited?: Edited; onClose: () => void; focusBack: () => HTMLElement | null }

export function MirrorDialog({ edited, onClose, focusBack, ...props }: Props) {
  return (
    <Dialog open={edited !== undefined} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent finalFocus={focusBack} className="popup fixed inset-0 z-40 m-auto h-fit max-h-[calc(100dvh-2rem)] w-110 max-w-[calc(100vw-2rem)] overflow-y-auto p-5">
        <DialogTitle className="mb-4 text-[15px] font-semibold">{edited?.source ? t.mirrorEdit : t.mirrorNew}</DialogTitle>
        {edited && <Form {...props} edited={edited} />}
      </DialogContent>
    </Dialog>
  )
}

function Form({ edited, state, online, freeFor, accountOf, onSave }: FormProps) {
  const isNew = !edited.source
  const [source, setSource] = useState(edited.source ?? "")
  const [targets, setTargets] = useState<string[]>(edited.target ? [edited.target] : [])
  const [shown, setShown] = useState<Shown>(edited.titled ? "title" : "busy")
  const [busy, setBusy] = useState(false)
  const free = source ? freeFor(source) : []
  const target = edited.target ? state.calendars.get(edited.target) : undefined
  // One that takes no more events can only be ended.
  const fixed = Boolean(target?.readOnly)
  /** Whether others see private events there only as busy. */
  const hides = targets.every((id) => ["googleCalendar", "microsoft365"].includes(state.connections.find((one) => one.id === state.calendars.get(id)?.connection)?.provider ?? ""))

  function pick(next: string) {
    const able = freeFor(next)
    setSource(next)
    setTargets(able.length === 1 ? [able[0].id] : [])
  }
  async function save(shown?: Shown) {
    if (busy) return
    setBusy(true)
    await onSave(source, targets, shown)
    setBusy(false)
  }
  return (
    <form
      className="flex flex-col gap-5"
      onSubmit={(event) => {
        event.preventDefault()
        void save(shown)
      }}
    >
      {isNew ? (
        <div>
          <p className="mb-1.5 font-medium">{t.mirrorFrom}</p>
          <Choice
            label={t.mirrorFrom} value={source} onChange={pick}
            items={[...(source ? [] : [{ value: "", label: t.mirrorPick }]), ...[...state.calendars.values()].filter(({ id }) => freeFor(id).length).map((one) => ({ value: one.id, label: `${one.name} (${accountOf(one)})`, mark: <Swatch color={one.color} /> }))]}
          />
        </div>
      ) : target && <p className="leading-relaxed wrap-anywhere">{t.mirrorPair(state.calendars.get(source)?.name ?? "", target.name)}</p>}
      {isNew && source && (
        <fieldset className="min-w-0">
          <legend className="mb-1 font-medium">{t.mirrorInto}</legend>
          {free.map((one) => (
            <Tick key={one.id} label={one.name} checked={targets.includes(one.id)} onChange={() => setTargets(targets.includes(one.id) ? targets.filter((id) => id !== one.id) : [...targets, one.id])}>
              <Swatch color={one.color} />
              <span className="truncate">{one.name}</span>
              <span className="truncate text-mute">{accountOf(one)}</span>
            </Tick>
          ))}
        </fieldset>
      )}
      {source && !fixed && (
        <RadioGroup aria-label={t.mirrorShow} value={shown} onValueChange={(next) => next && setShown(next as Shown)} className="flex flex-col gap-2">
          <span className="font-medium">{t.mirrorShow}</span>
          {([["busy", t.mirrorBusy, t.mirrorBusyText], ["title", t.mirrorTitled, `${t.mirrorTitledText(state.calendars.get(source)?.name ?? "")} ${hides ? t.mirrorEditorsSee : t.mirrorAllSee}`]] as const).map(([value, name, text]) => (
            <label key={value} className="flex cursor-pointer items-start gap-3 rounded-xl border border-line p-3 hover:border-edge has-data-checked:border-ink">
              <Radio value={value} aria-label={name} className="mt-0.5 grid size-4 shrink-0 place-items-center rounded-full border border-edge data-checked:border-ink data-checked:bg-ink">
                <RadioIndicator className="size-1.5 rounded-full bg-paper" />
              </Radio>
              <span className="min-w-0"><span className="block font-medium">{name}</span><span className="block leading-relaxed text-mute">{text}</span></span>
            </label>
          ))}
        </RadioGroup>
      )}
      {fixed && <p className="text-mute">{t.mirrorReadOnly}</p>}
      <div className="flex flex-wrap items-center justify-end gap-1.5">
        {!isNew && <button type="button" disabled={!online || busy} onClick={() => void save()} className="button -ml-3 mr-auto text-danger phone:order-last phone:mx-0 phone:basis-full phone:justify-center"><Icon name="trash" />{t.mirrorEnd}</button>}
        <DialogClose className="button">{t.cancel}</DialogClose>
        {!fixed && <button type="submit" disabled={!online || busy || !targets.length} className="button primary">{isNew ? t.mirrorStart : t.save}</button>}
      </div>
    </form>
  )
}
