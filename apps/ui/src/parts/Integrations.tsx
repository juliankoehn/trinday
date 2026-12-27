import { type ReactNode, useEffect, useRef } from "react"
import type { Connection } from "../api"
import { CATALOG, type Integration, nameOf } from "../catalog"
import { t } from "../i18n"
import { APPLE, type Grants, openApple } from "../shell"
import type { State, Store } from "../store"
import { Assistants } from "./Assistants"
import { Brand } from "./brands"
import { Connections } from "./Connections"
import { Icon } from "./icons"

const isIn = (connections: Connection[], provider: string) => connections.some((one) => one.provider === provider)

function Status({ integration, connections }: { integration: Integration; connections: Connection[] }) {
  const ready = <span className="flex shrink-0 items-center gap-1 font-medium"><Icon name="check" />{integration.category === "meetings" ? t.isReady : t.isConnected}</span>
  if (integration.category === "meetings") return !integration.via || isIn(connections, integration.via) ? ready : null
  // Only the server knows them.
  if (integration.category === "assistants") return null
  const own = connections.filter((connection) => connection.provider === integration.id)
  if (own.some((connection) => connection.state === "signIn")) return <span className="shrink-0 font-medium text-danger">{t.signInNeeded}</span>
  const refused = own.reduce((sum, connection) => sum + connection.refused.length, 0)
  if (refused > 0) return <span className="shrink-0 font-medium text-danger">{t.issues(refused)}</span>
  return own.length > 0 ? ready : null
}

type OverviewProps = { connections: Connection[]; /** The one the user comes back from. */ last?: string; onOpen: (id: string) => void }

function Overview({ connections, last, onOpen }: OverviewProps) {
  const back = useRef<HTMLButtonElement>(null)
  useEffect(() => back.current?.focus(), [])
  return (
    <>
      <h2 className="text-xl font-semibold tracking-tight">{t.sections.integrations}</h2>
      <p className="mt-1 text-mute">{t.integrationsText}</p>
      {(["calendars", "meetings", "assistants"] as const).map((category) => (
        <section key={category} aria-labelledby={`integrations-${category}`} className="mt-6">
          <h3 id={`integrations-${category}`} className="mb-2 font-semibold">{t.categories[category]}</h3>
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-3">
            {CATALOG.filter((one) => one.category === category).map((one) => (
              <li key={one.id}>
                <button ref={one.id === last ? back : undefined} type="button" onClick={() => onOpen(one.id)} className="flex size-full items-start gap-3 rounded-xl border border-line p-3.5 text-left hover:bg-side">
                  <Brand name={one.id} />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-2"><span className="flex-1 truncate text-sm font-semibold">{one.name}</span> <Status integration={one} connections={connections} /></span>
                    <span className="mt-0.5 block leading-relaxed text-mute">{one.summary}</span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </>
  )
}

const Points = ({ title, items }: { title: string; items: string[] }) => items.length > 0 && (
  <section className="border-t border-line py-5">
    <h3 className="mb-2 font-semibold">{title}</h3>
    <ul className="flex max-w-130 flex-col gap-2 leading-relaxed">
      {items.map((item) => <li key={item} className="flex gap-2"><span className="mt-0.5 text-mute"><Icon name="check" /></span>{item}</li>)}
    </ul>
  </section>
)

function Detail({ integration, connections, onBack, children }: { integration: Integration; connections: Connection[]; onBack: () => void; children: ReactNode }) {
  const title = useRef<HTMLHeadingElement>(null)
  useEffect(() => title.current?.focus(), [])
  return (
    <>
      <button type="button" onClick={onBack} className="button -ml-2 px-2 font-medium text-mute"><Icon name="left" />{t.sections.integrations}</button>
      <header className="mt-3 flex items-center gap-4">
        <Brand name={integration.id} large />
        <div className="min-w-0 flex-1">
          <h2 ref={title} tabIndex={-1} className="text-xl font-semibold tracking-tight outline-0">{integration.name}</h2>
          <p className="text-mute">{[integration.maker && t.madeBy(integration.maker), t.categories[integration.category]].filter(Boolean).join(" · ")}</p>
        </div>
        <Status integration={integration} connections={connections} />
      </header>
      <p className="my-5 max-w-130 text-sm leading-relaxed">{integration.description}</p>
      {children}
      <Points title={t.features} items={integration.features} />
      <Points title={t.accessAndData} items={integration.access} />
    </>
  )
}

/** Turns the address of the Apple account in a text into a link. */
function linked(text: string) {
  const [before, after] = text.split(APPLE)
  if (after === undefined) return text
  return (
    <>
      {before}
      <a href={`https://${APPLE}`} target="_blank" rel="noopener noreferrer" onClick={openApple} className="font-medium underline underline-offset-2">{APPLE}</a>
      {after}
    </>
  )
}

export const Steps = ({ items }: { items: string[] }) => (
  <ol className="mb-5 flex max-w-130 flex-col gap-2.5 leading-relaxed">
    {items.map((item, index) => (
      <li key={item} className="flex gap-3"><span aria-hidden="true" className="grid size-5.5 shrink-0 place-items-center rounded-full bg-hover text-xs font-semibold">{index + 1}</span><span className="min-w-0">{linked(item)}</span></li>
    ))}
  </ol>
)

type Props = { state: State; store: Store; grants?: Grants; /** The integration whose page is open. */ open?: string; onOpen: (id?: string) => void; onMessage: (text: string) => void }

export function Integrations({ state, store, grants, open, onOpen, onMessage }: Props) {
  const last = useRef<string>(undefined)
  const integration = CATALOG.find((one) => one.id === open)
  useEffect(() => {
    if (integration) last.current = integration.id
  }, [integration])
  if (!integration) return <Overview connections={state.connections} last={last.current} onOpen={onOpen} />
  return (
    <Detail key={integration.id} integration={integration} connections={state.connections} onBack={() => onOpen(undefined)}>
      {integration.category === "calendars" && <Connections provider={integration.id} state={state} store={store} grants={grants} guide={<Steps items={integration.steps} />} onMessage={onMessage} />}
      {integration.category === "assistants" && <Assistants store={store} online={state.status === "ready"} onMessage={onMessage} />}
      {integration.via && !isIn(state.connections, integration.via) && (
        <div className="mb-5 max-w-130 rounded-xl bg-side p-4 leading-relaxed">
          <p>{t.viaAccount(integration.name, nameOf(integration.via))}</p>
          <button type="button" onClick={() => onOpen(integration.via)} className="button primary mt-3">{t.connectAccount(nameOf(integration.via))}</button>
        </div>
      )}
    </Detail>
  )
}
