import { useEffect, useRef, useState } from "react"
import { ApiError, type Calendar, type Included } from "../api"
import { nameOf } from "../catalog"
import { t } from "../i18n"
import type { State, Store } from "../store"
import { Swatch } from "./Choice"
import { Icon } from "./icons"
import { type Edited, type Look, MirrorDialog } from "./MirrorDialog"
import { Panel } from "./Panel"
import { PausedBadge } from "./PlanEnd"

type Props = { state: State; store: Store; /** Leads to where accounts are connected. */ onConnect: () => void; /** Only where there are plans. */ included?: Included; onPlan: () => void; onMessage: (text: string) => void }

/** The server knows what comes into each calendar. People think the other way: this calendar shows up there. */
export function Mirrors({ state, store, onConnect, included, onPlan, onMessage }: Props) {
  const online = state.status === "ready"
  const [edited, setEdited] = useState<Edited>()
  const page = useRef<HTMLDivElement>(null)
  const opener = useRef<HTMLElement>(null)
  function open(next: Edited, button: HTMLElement) {
    opener.current = button
    setEdited(next)
  }
  useEffect(() => void store.refresh(), [store])

  const calendars = [...state.calendars.values()]
  const accountOf = ({ connection }: Calendar) => {
    const found = state.connections.find((one) => one.id === connection)
    return found ? `${nameOf(found.provider)}, ${found.account}` : t.ownCalendar
  }
  const into = (target: string) => state.mirrors.find((mirror) => mirror.target === target)
  /** Where a calendar could show up and does not yet. */
  const freeFor = (source: string) => calendars.filter((one) => one.id !== source && !one.readOnly && !into(one.id)?.sources.includes(source))
  const pairs = calendars.flatMap((source) => calendars.flatMap((target) => {
    const mirror = into(target.id)
    return mirror?.sources.includes(source.id) ? [{ source, target, titled: Boolean(mirror.titled?.includes(source.id)), color: mirror.colors?.[source.id] }] : []
  }))
  const isPaused = (source: string, target: string) => Boolean(included?.paused.copies.some((copy) => copy.source === source && copy.target === target))
  const troubled = state.mirrors.filter((mirror) => mirror.refused > 0 && state.calendars.has(mirror.target))
  const canAdd = calendars.some(({ id }) => freeFor(id).length > 0)

  async function save(source: string, targets: string[], look?: Look) {
    try {
      for (const target of targets) {
        const { sources = [], titled = [], colors = {} } = store.get().mirrors.find((mirror) => mirror.target === target) ?? {}
        const and = (ids: string[], more: boolean) => [...ids.filter((id) => id !== source), ...(more ? [source] : [])]
        const { [source]: _, ...others } = colors
        await store.mirror(target, and(sources, look !== undefined), and(titled, Boolean(look?.titled)), { ...others, ...(look?.color && { [source]: look.color }) })
      }
      setEdited(undefined)
    } catch (error) {
      onMessage(error instanceof ApiError && error.kind === "plan" ? t.planSyncLimit : t.connectFailed)
    }
  }
  const add = (primary?: boolean) => (
    <button type="button" data-add="" disabled={!online} onClick={(event) => open({}, event.currentTarget)} className={`button shrink-0 ${primary ? "primary" : "border border-line bg-paper"}`}><Icon name="plus" />{t.mirrorNew}</button>
  )

  return (
    <div ref={page}>
      {!online && <p className="mb-3 text-mute">{t.deleteAccountOffline}</p>}
      <Panel title={t.mirrorList} text={t.mirrorsText} action={canAdd && pairs.length > 0 && add()}>
        {pairs.length > 0 ? (
          <ul>
            {pairs.map(({ source, target, titled, color }) => {
              const name = t.mirrorPair(source.name, target.name)
              return (
                <li key={`${source.id} ${target.id}`} aria-label={name} className="flex items-center gap-4 border-b border-line px-5 py-3.5 last:border-b-0 phone:px-4">
                  <div className="grid min-w-0 flex-1 grid-cols-[1fr_1rem_1fr] items-center gap-3 phone:grid-cols-1 phone:gap-1">
                    <Side calendar={source} account={accountOf(source)} />
                    <span className="text-mute phone:hidden"><Icon name="right" /></span>
                    <span className="flex min-w-0 items-center gap-2 phone:items-start">
                      <span className="mt-0.5 hidden text-mute phone:block"><Icon name="right" /></span>
                      <span className="min-w-0 flex-1"><Side calendar={target} account={target.readOnly ? t.mirrorReadOnly : accountOf(target)} /></span>
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-3 phone:flex-col phone:items-end phone:gap-1.5">
                    <span className="flex flex-col items-end gap-1">
                      <span className="flex items-center gap-1.5 rounded-[5px] bg-hover px-1.5 py-0.5 text-xs font-medium">{color && <span role="img" aria-label={t.colors[color as keyof typeof t.colors]} title={t.mirrorColor} data-color={color} className="size-2 rounded-full bg-(--tone)" />}{titled ? t.mirrorTitled : t.mirrorBusy}</span>
                      {isPaused(source.id, target.id) && <PausedBadge />}
                    </span>
                    <button type="button" disabled={!online} aria-label={`${t.edit}: ${name}`} title={t.edit} onClick={(event) => open({ source: source.id, target: target.id, titled, color }, event.currentTarget)} className="icon-button"><Icon name="edit" /></button>
                  </div>
                </li>
              )
            })}
          </ul>
        ) : (
          <div className="flex flex-col items-center px-5 py-10 text-center">
            <p className="font-semibold">{t.mirrorNone}</p>
            <p className="mt-1 mb-4 max-w-100 leading-relaxed text-mute">{calendars.length < 2 ? t.mirrorNeedsTwo : canAdd ? t.mirrorNoneText : t.mirrorNoTarget}</p>
            {canAdd ? add(true) : <button type="button" onClick={onConnect} className="button bg-side"><Icon name="plus" />{t.addAccount}</button>}
          </div>
        )}
      </Panel>
      {pairs.some(({ source, target }) => isPaused(source.id, target.id)) && <p className="mt-3 leading-relaxed text-mute">{t.planEnd.copiesWhy} <button type="button" onClick={onPlan} className="font-medium text-ink underline">{t.planEnd.look}</button></p>}
      {pairs.length > 0 && !canAdd && <p className="mt-3 text-mute">{t.mirrorAllTaken}</p>}
      {troubled.map(({ target, sources, refused }) => {
        const { name, color } = state.calendars.get(target)!
        const title = sources.length ? name : t.mirrorLeftIn(name)
        return (
          <section key={target} aria-label={title} className="mt-4 rounded-xl border border-line px-5 py-4 phone:px-4">
            <h3 className="flex items-center gap-2 font-semibold"><Swatch color={color} /><span className="truncate">{title}</span></h3>
            <p className="mt-1 text-danger">{sources.length ? t.mirrorRefused(refused) : t.mirrorLeft(refused)}</p>
          </section>
        )
      })}
      <MirrorDialog
        edited={edited} state={state} online={online} freeFor={freeFor} accountOf={accountOf} onSave={save} onClose={() => setEdited(undefined)}
        // The button that opened it may be gone with its row.
        focusBack={() => (opener.current?.isConnected ? opener.current : page.current?.querySelector<HTMLElement>("[data-add]") ?? null)}
      />
    </div>
  )
}

const Side = ({ calendar, account }: { calendar: Calendar; account: string }) => (
  <span className="flex min-w-0 items-start gap-2.5">
    <span className="mt-0.75 flex"><Swatch color={calendar.color} /></span>
    <span className="min-w-0"><span className="block truncate font-medium">{calendar.name}</span><span className="block truncate text-mute" title={account}>{account}</span></span>
  </span>
)
