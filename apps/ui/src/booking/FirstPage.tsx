import { useEffect, useState } from "react"
import { ApiError } from "../api"
import { t } from "../i18n"
import { Icon } from "../parts/icons"
import type { State, Store } from "../store"
import type { Setup } from "./api"
import { type Run, siteOf, Start } from "./Bookings"
import { copyLink, w } from "./words"

type Props = { state: State; store: Store; name?: string; /** Leads to the first booking type. */ onOffer: () => void; onMessage: (text: string) => void }

/** The booking page as the last step for someone new. */
export function FirstPage({ state, store, name, onOffer, onMessage }: Props) {
  const [setup, setSetup] = useState<Setup>()
  const [failed, setFailed] = useState(false)
  const [again, setAgain] = useState(0)
  const online = state.status === "ready"
  useEffect(() => {
    if (!online) return
    let current = true
    setFailed(false)
    store.booking().then((next) => current && setSetup(next), () => current && setFailed(true))
    return () => void (current = false)
  }, [store, online, again])
  const run: Run = async (command) => {
    try {
      setSetup(await store.booking(command))
    } catch (error) {
      return error instanceof ApiError ? error.kind : "unavailable"
    }
  }
  if (!setup) return failed || !online ? (
    <div className="flex flex-col items-start gap-3">
      <p role="alert">{w.unreachable}</p>
      <button type="button" disabled={!online} onClick={() => setAgain((n) => n + 1)} className="button bg-side">{w.retry}</button>
    </div>
  ) : <p aria-busy className="h-60" />
  if (!setup.page) return <div className="-mt-6 [&_h2]:text-2xl"><Start setup={setup} state={state} run={run} name={name} onStarted={() => {}} /></div>
  const link = `${siteOf(setup)}/b/${setup.page.handle}`
  return (
    <section>
      <h1 className="text-2xl font-semibold tracking-tight text-balance">{t.welcome.pageReady}</h1>
      <p className="mt-1.5 mb-5 max-w-120 leading-relaxed text-mute">{t.welcome.pageReadyText}</p>
      <div className="mb-5 flex items-center gap-1.5 rounded-[10px] bg-side p-2 pl-3">
        <span className="min-w-0 flex-1 truncate font-medium select-text">{link.replace(/^https?:\/\//, "")}</span>
        <button type="button" onClick={() => void copyLink(link, onMessage)} className="button"><Icon name="copy" />{w.copyLink}</button>
      </div>
      <button type="button" onClick={onOffer} className="button primary h-9 px-5">{t.welcome.firstOffer}</button>
    </section>
  )
}
