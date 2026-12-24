import { useEffect, useRef, useState } from "react"
import type { Calendar } from "../api"
import { nameOf } from "../catalog"
import { t } from "../i18n"
import type { State, Store } from "../store"
import { Choice, Swatch } from "./Choice"
import { Tick } from "./Tick"

type Props = { state: State; store: Store; onMessage: (text: string) => void }

/** The server knows what comes into each calendar. People think the other way: this calendar shows up there. */
export function Mirrors({ state, store, onMessage }: Props) {
  const online = state.status === "ready"
  // Calendars the user picked that are not copied anywhere yet, so the server does not know about them.
  const [added, setAdded] = useState<string[]>([])
  const intro = useRef<HTMLParagraphElement>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => void store.refresh(), [store])

  const calendars = [...state.calendars.values()]
  const account = (calendar: Calendar) => {
    const connection = state.connections.find((one) => one.id === calendar.connection)
    return connection && `${nameOf(connection.provider)}, ${connection.account}`
  }
  /** Whether others see private events there only as busy. */
  const hides = (calendar: Calendar) => ["googleCalendar", "microsoft365"].includes(state.connections.find((one) => one.id === calendar.connection)?.provider ?? "")
  const into = (target: string) => state.mirrors.find((mirror) => mirror.target === target)
  const copied = (source: string) => state.mirrors.some((mirror) => mirror.sources.includes(source))
  const shown = calendars.filter(({ id }) => copied(id) || added.includes(id))
  const free = calendars.filter((calendar) => !shown.includes(calendar))
  const left = state.mirrors.filter((mirror) => !mirror.sources.length && mirror.refused > 0 && state.calendars.has(mirror.target))

  const add = (source: string) => setAdded((all) => (all.includes(source) ? all : [...all, source]))
  async function save(source: string, targets: string[], on: boolean, withTitle = false) {
    if (busy) return false
    setBusy(true)
    // Keeps the block in place when its last calendar is switched off.
    add(source)
    try {
      for (const target of targets) {
        const { sources = [], titled = [] } = into(target) ?? {}
        const and = (ids: string[], more: boolean) => [...ids.filter((id) => id !== source), ...(more ? [source] : [])]
        await store.mirror(target, and(sources, on), and(titled, on && withTitle))
      }
      return true
    } catch {
      onMessage(t.connectFailed)
      return false
    } finally {
      setBusy(false)
    }
  }
  async function end(source: string) {
    const targets = state.mirrors.filter((mirror) => mirror.sources.includes(source)).map((mirror) => mirror.target)
    if (!(await save(source, targets, false))) return
    setAdded((all) => all.filter((id) => id !== source))
    // Its button is gone.
    intro.current?.focus()
  }

  return (
    <>
      <p ref={intro} tabIndex={-1} className="mb-5 outline-0 max-w-130 leading-relaxed text-mute">{t.mirrorsText}</p>
      {!online && <p className="mb-3 text-mute">{t.deleteAccountOffline}</p>}
      {shown.map((calendar) => {
        const source = calendar.id
        // One that takes no more events only stays in the list to be switched off.
        const targets = calendars.filter((one) => one.id !== source && (!one.readOnly || into(one.id)?.sources.includes(source)))
        return (
          <section key={source} aria-label={t.mirrorFrom(calendar.name)} className="border-t border-line py-5">
            <div className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                <h3 className="flex items-center gap-2 font-semibold"><Swatch color={calendar.color} /><span className="truncate">{t.mirrorFrom(calendar.name)}</span></h3>
                <p className="text-mute">{account(calendar) ?? t.ownCalendar}</p>
              </div>
              <button type="button" disabled={!online} aria-disabled={busy} aria-label={`${t.mirrorEnd}: ${calendar.name}`} onClick={() => void end(source)} className="button shrink-0 bg-side text-danger">{t.mirrorEnd}</button>
            </div>
            {targets.length ? (
              <fieldset className="mt-3 min-w-0" disabled={!online}>
                <legend className="mb-1 font-medium">{t.mirrorInto}</legend>
                {targets.map((one) => {
                  const mirror = into(one.id)
                  const on = Boolean(mirror?.sources.includes(source))
                  const titled = Boolean(mirror?.titled?.includes(source))
                  return (
                    <div key={one.id}>
                      <Tick label={one.name} disabled={!online} checked={on} onChange={() => void save(source, [one.id], !on)}>
                        <Swatch color={one.color} />
                        <span className="truncate">{one.name}</span>
                        <span className="truncate text-mute">{one.readOnly ? t.mirrorReadOnly : account(one)}</span>
                      </Tick>
                      {on && !one.readOnly && (
                        <div className="mb-2 pl-7">
                          <span className="block w-56 max-w-full">
                            <Choice
                              label={t.mirrorShownAs(calendar.name, one.name)}
                              value={titled ? "title" : "busy"}
                              items={[{ value: "busy", label: t.mirrorBusy }, { value: "title", label: t.mirrorTitled }]}
                              onChange={(next) => online && void save(source, [one.id], true, next === "title")}
                            />
                          </span>
                          {titled && <p className="mt-1 max-w-110 text-mute">{hides(one) ? t.mirrorEditorsSee : t.mirrorAllSee}</p>}
                        </div>
                      )}
                      {on && mirror!.refused > 0 && <p className="pl-7 text-danger">{t.mirrorRefused(mirror!.refused)}</p>}
                    </div>
                  )
                })}
              </fieldset>
            ) : <p className="mt-3">{t.mirrorNoTarget}</p>}
          </section>
        )
      })}
      {left.map(({ target, refused }) => {
        const { name, color } = state.calendars.get(target)!
        return (
          <section key={target} aria-label={t.mirrorLeftIn(name)} className="border-t border-line py-5">
            <h3 className="flex items-center gap-2 font-semibold"><Swatch color={color} /><span className="truncate">{t.mirrorLeftIn(name)}</span></h3>
            <p className="mt-2 text-danger">{t.mirrorLeft(refused)}</p>
          </section>
        )
      })}
      {calendars.length > 1 && free.length > 0 && (
        <section aria-label={t.mirrorAdd} className="border-t border-line py-5">
          <h3 className="mb-2 font-semibold">{t.mirrorAdd}</h3>
          <div className="w-72 max-w-full">
            <Choice label={t.mirrorAdd} value="" items={[{ value: "", label: t.mirrorPick }, ...free.map((one) => ({ value: one.id, label: one.name, mark: <Swatch color={one.color} /> }))]} onChange={add} />
          </div>
        </section>
      )}
      {calendars.length < 2 && <p className="border-t border-line py-5">{t.mirrorNeedsTwo}</p>}
    </>
  )
}
