import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox"
import { useEffect, useRef, useState } from "react"
import type { Calendar } from "../api"
import { nameOf } from "../catalog"
import { t } from "../i18n"
import type { State, Store } from "../store"
import { Choice, Swatch } from "./Choice"
import { Icon } from "./icons"

type Props = { state: State; store: Store; onMessage: (text: string) => void }

export function Mirrors({ state, store, onMessage }: Props) {
  const online = state.status === "ready"
  // Calendars the user chose that have no sources yet, so the server does not know about them.
  const [added, setAdded] = useState<string[]>([])
  const intro = useRef<HTMLParagraphElement>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => void store.refresh(), [store])

  const calendars = [...state.calendars.values()]
  const account = (calendar: Calendar) => {
    const connection = state.connections.find((one) => one.id === calendar.connection)
    return connection && `${nameOf(connection.provider)}, ${connection.account}`
  }
  const known = state.mirrors.filter((mirror) => state.calendars.has(mirror.target))
  const shown = [...known, ...added.filter((id) => state.calendars.has(id) && !known.some((mirror) => mirror.target === id)).map((target) => ({ target, sources: [] as string[], refused: 0 }))]
  const free = calendars.filter((calendar) => !calendar.readOnly && !shown.some((mirror) => mirror.target === calendar.id))

  const add = (target: string) => setAdded((all) => (all.includes(target) ? all : [...all, target]))
  async function save(target: string, sources: string[]) {
    if (busy) return false
    setBusy(true)
    // Keeps the block in place when its last calendar is switched off.
    add(target)
    try {
      await store.mirror(target, sources)
      return true
    } catch {
      onMessage(t.connectFailed)
      return false
    } finally {
      setBusy(false)
    }
  }
  async function end(target: string) {
    if (known.some((mirror) => mirror.target === target) && !(await save(target, []))) return
    setAdded((all) => all.filter((id) => id !== target))
    // Its button is gone.
    intro.current?.focus()
  }

  return (
    <>
      <p ref={intro} tabIndex={-1} className="mb-5 outline-0 max-w-130 leading-relaxed text-mute">{t.mirrorsText}</p>
      {!online && <p className="mb-3 text-mute">{t.deleteAccountOffline}</p>}
      {shown.map(({ target, sources, refused }) => {
        const calendar = state.calendars.get(target)!
        const fixed = !online || Boolean(calendar.readOnly)
        return (
          <section key={target} aria-label={t.mirrorInto(calendar.name)} className="border-t border-line py-5">
            <div className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                <h3 className="flex items-center gap-2 font-semibold"><Swatch color={calendar.color} /><span className="truncate">{t.mirrorInto(calendar.name)}</span></h3>
                <p className="text-mute">{account(calendar) ?? t.ownCalendar}</p>
              </div>
              {(sources.length > 0 || added.includes(target)) && <button type="button" disabled={!online} aria-disabled={busy} aria-label={`${t.mirrorEnd}: ${calendar.name}`} onClick={() => void end(target)} className="button shrink-0 bg-side text-danger">{t.mirrorEnd}</button>}
            </div>
            <fieldset className="mt-3" disabled={fixed}>
              <legend className="mb-1 font-medium">{t.mirrorFrom}</legend>
              {calendars.filter((one) => one.id !== target).map((one) => {
                const on = sources.includes(one.id)
                return (
                  <label key={one.id} className="-mx-1.5 flex min-h-8 cursor-pointer items-center gap-2.5 rounded-[7px] px-1.5 hover:bg-hover">
                    <Checkbox aria-label={one.name} disabled={fixed} checked={on} onCheckedChange={() => void save(target, on ? sources.filter((id) => id !== one.id) : [...sources, one.id])} className="grid size-4.5 shrink-0 cursor-pointer place-items-center rounded-[5px] border-[1.6px] border-edge data-checked:border-ink data-checked:bg-ink data-checked:text-paper [&_svg]:size-3">
                      <CheckboxIndicator><Icon name="check" /></CheckboxIndicator>
                    </Checkbox>
                    <Swatch color={one.color} />
                    <span className="truncate">{one.name}</span>
                    {account(one) && <span className="truncate text-mute">{account(one)}</span>}
                  </label>
                )
              })}
            </fieldset>
            {calendar.readOnly && <p className="mt-2 text-mute">{t.mirrorReadOnly}</p>}
            {refused > 0 && <p className="mt-2 text-danger">{sources.length > 0 ? t.mirrorRefused(refused) : t.mirrorLeft(refused)}</p>}
          </section>
        )
      })}
      {calendars.length > 1 && free.length > 0 && (
        <section aria-label={t.mirrorAdd} className="border-t border-line py-5">
          <h3 className="mb-2 font-semibold">{t.mirrorAdd}</h3>
          <div className="w-72">
            <Choice label={t.mirrorTarget} value="" items={[{ value: "", label: t.mirrorTarget }, ...free.map((one) => ({ value: one.id, label: one.name, mark: <Swatch color={one.color} /> }))]} onChange={add} />
          </div>
        </section>
      )}
      {calendars.length < 2 && <p className="border-t border-line py-5">{t.mirrorNeedsTwo}</p>}
    </>
  )
}
