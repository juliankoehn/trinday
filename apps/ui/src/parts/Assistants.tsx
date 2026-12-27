import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { useEffect, useRef, useState } from "react"
import { ApiError, type Assistant, type Asking, type Assistants as Known, type Right, RIGHTS } from "../api"
import { locale, t } from "../i18n"
import type { Store } from "../store"
import { Brand } from "./brands"
import { Icon } from "./icons"
import { Steps } from "./Integrations"
import { Tick } from "./Tick"

const a = t.assistants
const dayText = (at: string) => new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(new Date(at))

/** Where to point a program with an AI, and those that are in. */
export function Assistants({ store, online, onMessage }: { store: Store; online: boolean; onMessage: (text: string) => void }) {
  const [known, setKnown] = useState<Known>()
  const [failed, setFailed] = useState(false)
  const [leaving, setLeaving] = useState<Assistant>()
  const [busy, setBusy] = useState(false)
  /** Its name stays while the dialog closes. */
  const shown = useRef<Assistant>(undefined)
  if (leaving) shown.current = leaving
  useEffect(() => {
    if (!online) return
    let current = true
    const load = () => store.assistants().then((known) => { if (current) { setKnown(known); setFailed(false) } }, () => current && setFailed(true))
    void load()
    // The user allows it in another window and comes back.
    addEventListener("focus", load)
    return () => {
      current = false
      removeEventListener("focus", load)
    }
  }, [store, online])
  async function dismiss({ id, name }: Assistant) {
    setBusy(true)
    try {
      await store.dismissAssistant(id)
      setKnown((known) => known && { ...known, assistants: known.assistants.filter((one) => one.id !== id) })
      onMessage(a.gone(name))
    } catch {
      onMessage(t.connectFailed)
    } finally {
      setBusy(false)
      setLeaving(undefined)
    }
  }
  const url = known?.url
  return (
    <>
      {!known && (failed || !online) && <p className="mb-5 text-mute">{a.away}</p>}
      {url && (
        <section className="border-t border-line py-5">
          <h3 className="mb-3 font-semibold">{a.setUp}</h3>
          <Steps items={a.steps} />
          <div className="flex max-w-130 items-center gap-2 rounded-xl bg-side py-2 pr-2 pl-4">
            <code className="min-w-0 flex-1 truncate font-mono text-[13px] select-all">{url}</code>
            <button type="button" onClick={() => void navigator.clipboard.writeText(url).then(() => onMessage(a.copied), () => onMessage(a.notCopied))} className="button shrink-0 bg-paper">{a.copy}</button>
          </div>
        </section>
      )}
      {known && known.assistants.length > 0 && (
        <section aria-labelledby="assistants-in" className="border-t border-line py-5">
          <h3 id="assistants-in" className="mb-2 font-semibold">{a.connected}</h3>
          <ul className="flex max-w-130 flex-col divide-y divide-line">
            {known.assistants.map((one) => (
              <li key={one.id} className="flex items-center gap-3 py-2.5">
                <div className="min-w-0 flex-1 leading-relaxed">
                  <p className="truncate font-medium">{one.name} <span className="font-normal text-mute">{one.host}</span></p>
                  <p className="text-mute">{one.rights.map((right) => a.rights[right].name).join(", ")}</p>
                  <p className="text-mute">{one.usedAt ? a.used(dayText(one.usedAt)) : a.since(dayText(one.createdAt))}</p>
                </div>
                <button type="button" disabled={!online} aria-label={a.disconnectNamed(one.name)} onClick={() => setLeaving(one)} className="button shrink-0 bg-side text-danger">{t.disconnect}</button>
              </li>
            ))}
          </ul>
        </section>
      )}
      <AlertDialog open={leaving !== undefined} onOpenChange={(open) => !open && !busy && setLeaving(undefined)}>
        <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
        <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-100 max-w-[calc(100vw-2rem)] p-5">
          <AlertDialogTitle className="text-[15px] font-semibold">{a.disconnectTitle(shown.current?.name ?? "")}</AlertDialogTitle>
          <AlertDialogDescription className="mt-1 mb-4 text-mute">{a.disconnectText}</AlertDialogDescription>
          <div className="flex justify-end gap-1.5">
            <AlertDialogClose disabled={busy} className="button">{t.cancel}</AlertDialogClose>
            <button type="button" aria-disabled={busy} onClick={() => !busy && void dismiss(shown.current!)} className="button text-danger">{busy ? t.disconnecting : t.disconnect}</button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

type ConnectProps = { store: Store; /** Whether the server can be asked. */ ready: boolean; offline: boolean; /** Whose calendar it is about. */ email?: string; onHome: () => void; leave?: (to: string) => void }

/** Asks the user whether a program with an AI may in. It sent them here, and gets the answer at its own address. */
export function Connect({ store, ready, offline, email, onHome, leave = (to) => location.assign(to) }: ConnectProps) {
  const [request] = useState(() => Object.fromEntries(new URLSearchParams(location.search)))
  const [asking, setAsking] = useState<Asking>()
  const [rights, setRights] = useState<Right[]>()
  const [problem, setProblem] = useState<"wrong" | "away">()
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const title = useRef<HTMLHeadingElement>(null)
  useEffect(() => {
    if (!ready) return
    let current = true
    store.describeAssistant(request).then(
      (asking) => {
        if (!current) return
        setAsking(asking)
        // Asked again after the connection was gone, what the user chose stays.
        setRights((chosen) => chosen ?? asking.rights)
        setProblem(undefined)
      },
      (reason) => current && setProblem(reason instanceof ApiError && reason.kind !== "unavailable" ? "wrong" : "away"),
    )
    return () => void (current = false)
  }, [store, ready, request])
  useEffect(() => title.current?.focus(), [asking, problem])
  async function allow() {
    setBusy(true)
    setError(undefined)
    try {
      leave((await store.admitAssistant(request, rights!)).url)
    } catch (reason) {
      setError(reason instanceof ApiError && reason.kind === "tooMany" ? a.tooMany : t.connectFailed)
      setBusy(false)
    }
  }
  const heading = "text-2xl font-semibold tracking-tight text-balance outline-0 wrap-anywhere"
  const away = problem === "away" || (offline && !problem)
  if (!asking && !problem && !offline) return <main className="h-full bg-paper" aria-busy />
  return (
    <main className="h-full overflow-y-auto bg-paper">
      <div className="mx-auto flex min-h-full max-w-110 flex-col justify-center px-6 py-10 phone:px-4">
        <Brand name="assistants" large />
        {!asking && (
          <>
            <h1 ref={title} tabIndex={-1} className={`mt-5 ${heading}`}>{away ? a.awayTitle : a.wrongTitle}</h1>
            <p className="mt-1.5 mb-6 leading-relaxed text-mute">{away ? t.connectFailed : a.wrongText}</p>
            <div><button type="button" onClick={onHome} className="button h-9 bg-side px-5">{t.welcome.toCalendar}</button></div>
          </>
        )}
        {asking && (
          <>
            <h1 ref={title} tabIndex={-1} className={`mt-5 ${heading}`}>{a.ask(asking.name)}</h1>
            <p className="mt-1.5 leading-relaxed text-mute">{a.goesTo} <strong className="font-semibold text-ink wrap-anywhere">{asking.host}</strong>. {a.goesToText}</p>
            <fieldset disabled={busy} className="mt-6 flex min-w-0 flex-col gap-1">
              <legend className="mb-1.5 font-semibold">{a.may}</legend>
              {RIGHTS.filter((right) => asking.rights.includes(right)).map((right) => (
                <Tick
                  key={right} label={a.rights[right].name} checked={!!rights?.includes(right)} disabled={right === "read"}
                  onChange={() => setRights((now = []) => (now.includes(right) ? now.filter((one) => one !== right) : [...now, right]))}
                >
                  <span className="min-w-0 py-1.5 leading-snug"><span className="block font-medium">{a.rights[right].name}</span><span className="block text-mute">{a.rights[right].text}</span></span>
                </Tick>
              ))}
            </fieldset>
            <p className="mt-5 flex gap-2 leading-relaxed text-mute"><span className="mt-0.5"><Icon name="lock" /></span><span>{a.privacy}</span></p>
            {error && <p role="alert" className="mt-4 text-danger">{error}</p>}
            <div className="mt-6 flex gap-2">
              <button type="button" aria-disabled={busy} onClick={() => !busy && void allow()} className="button primary h-9 px-5">{busy ? t.connecting : a.allow}</button>
              <button type="button" disabled={busy} onClick={() => leave(asking.deny)} className="button h-9 px-4">{t.cancel}</button>
            </div>
            {email && <p className="mt-6 text-mute wrap-anywhere">{a.account(email)}</p>}
          </>
        )}
      </div>
    </main>
  )
}
