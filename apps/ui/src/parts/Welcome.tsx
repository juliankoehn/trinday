import { type ReactNode, useEffect, useRef, useState } from "react"
import { FirstPage } from "../booking/Area"
import { CATALOG } from "../catalog"
import { t } from "../i18n"
import { type Grants, isGranted } from "../shell"
import type { State, Store } from "../store"
import { Brand } from "./brands"
import { Connections } from "./Connections"
import { Icon } from "./icons"
import { Steps } from "./Integrations"

export const WELCOME = ["calendars", "events", "page"] as const
export type WelcomeStep = (typeof WELCOME)[number]

const Title = ({ children, text }: { children: ReactNode; text: string }) => {
  const title = useRef<HTMLHeadingElement>(null)
  useEffect(() => title.current?.focus(), [])
  return (
    <>
      <h1 ref={title} tabIndex={-1} className="text-2xl font-semibold tracking-tight text-balance outline-0">{children}</h1>
      <p className="mt-1.5 mb-6 max-w-120 leading-relaxed text-mute">{text}</p>
    </>
  )
}

type Props = {
  step: WelcomeStep; state: State; store: Store; grants?: Grants
  /** The provider the browser just came back from. */
  from?: string
  /** Suggested for the booking page. */
  name?: string
  /** The settings for new events. */
  events: ReactNode
  onStep: (step: WelcomeStep) => void
  /** Leads to the first booking type, or to the calendar. */
  onDone: (to: "calendar" | "offer") => void
  onMessage: (text: string) => void
}

/** What someone new sees first: their calendars, how new events start, and a page for bookings. Everything can wait. */
export function Welcome({ step, state, store, grants, from, name, events, onStep, onDone, onMessage }: Props) {
  const [open, setOpen] = useState(() => (isGranted() ? from : undefined))
  const at = WELCOME.indexOf(step)
  const provider = step === "calendars" ? CATALOG.find(({ id }) => id === open) : undefined
  const connected = state.connections.length > 0
  const head = useRef<HTMLHeadingElement>(null)
  useEffect(() => head.current?.focus(), [provider])
  const next = WELCOME[at + 1]
  return (
    <main className="h-full overflow-y-auto bg-paper">
      <div className="mx-auto flex min-h-full max-w-150 flex-col px-6 py-6 phone:px-4">
        <header className="mb-[clamp(1.5rem,7vh,4.5rem)] flex h-9 items-center gap-3">
          <ol aria-label={t.welcome.progress} className="flex flex-1 gap-1.5">
            {WELCOME.map((one, index) => (
              <li key={one} aria-current={one === step ? "step" : undefined} className={`h-1 w-9 rounded-full ${index <= at ? "bg-ink" : "bg-hover"}`}><span className="sr-only">{t.welcome.steps[one]}</span></li>
            ))}
          </ol>
          <button type="button" onClick={() => onDone("calendar")} className="button text-mute">{t.welcome.skip}</button>
        </header>
        <div key={provider ? provider.id : step} className="enter">
          {step === "calendars" && !provider && (
            <>
              <Title text={t.welcome.calendarsText}>{t.welcome.calendars}</Title>
              <ul className="flex flex-col gap-2">
                {CATALOG.filter(({ category, available }) => category === "calendars" && available).map((one) => {
                  const accounts = state.connections.filter((connection) => connection.provider === one.id)
                  return (
                    <li key={one.id}>
                      <button type="button" onClick={() => setOpen(one.id)} className="flex w-full items-center gap-3.5 rounded-xl border border-line p-3 text-left hover:bg-side">
                        <Brand name={one.id} />
                        <span className="min-w-0 flex-1">
                          <span className="block text-sm font-semibold">{one.name}</span>
                          <span className="block truncate text-mute">{accounts.map(({ account }) => account).join(", ") || one.summary}</span>
                        </span>
                        {accounts.length > 0 ? <span className="flex shrink-0 items-center gap-1 font-medium"><Icon name="check" />{t.isConnected}</span> : <Icon name="right" />}
                      </button>
                    </li>
                  )
                })}
              </ul>
            </>
          )}
          {provider && (
            <>
              <button type="button" onClick={() => setOpen(undefined)} className="button -ml-2 mb-3 px-2 font-medium text-mute"><Icon name="left" />{t.welcome.allAccounts}</button>
              <div className="mb-5 flex items-center gap-3.5"><Brand name={provider.id} large /><h1 ref={head} tabIndex={-1} className="text-xl font-semibold tracking-tight outline-0">{provider.name}</h1></div>
              <Connections provider={provider.id} state={state} store={store} grants={grants} guide={<Steps items={provider.steps} />} onMessage={onMessage} />
            </>
          )}
          {step === "events" && (
            <>
              <Title text={t.welcome.eventsText}>{t.welcome.events}</Title>
              {events}
            </>
          )}
          {step === "page" && <FirstPage state={state} store={store} name={name} onOffer={() => onDone("offer")} onMessage={onMessage} />}
        </div>
        <footer className="mt-auto flex items-center justify-between gap-2 pt-10 pb-2">
          {at > 0 ? <button type="button" onClick={() => onStep(WELCOME[at - 1])} className="button h-9 px-4">{t.welcome.back}</button> : <span />}
          {next
            ? <button type="button" onClick={() => onStep(next)} className={`button h-9 px-5 ${step === "calendars" && !connected ? "bg-side" : "primary"}`}>{step === "calendars" && !connected ? t.welcome.without : t.next}</button>
            : <button type="button" onClick={() => onDone("calendar")} className="button h-9 bg-side px-5">{t.welcome.toCalendar}</button>}
        </footer>
      </div>
    </main>
  )
}
