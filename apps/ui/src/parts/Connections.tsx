import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react"
import { ApiError, type Connection, type Login } from "../api"
import { viewTz } from "../core"
import { dayOf, now } from "../dates"
import { format, formatTime, lang, t } from "../i18n"
import { type Grants, isGranted, openPolicy, takeGrant } from "../shell"
import type { State, Store } from "../store"
import { nameOf } from "../catalog"
import { CalendarSwitches } from "./CalendarSwitches"

/** Looks again while a synchronisation runs, because one without changes tells nobody. */
const LOOKS = 6
const LOOK_MS = 1500

/** What the form of a provider asks for and says. */
const FORMS: Record<string, { account: string; password: string; hint: string; refused: string }> = {
  icloud: { account: t.appleAccount, password: t.appPassword, hint: t.appPasswordText, refused: t.connectRefused },
  nextcloud: { account: t.userName, password: t.nextcloudPassword, hint: t.passwordStored, refused: t.signInRefused },
  caldav: { account: t.userName, password: t.password, hint: t.passwordStored, refused: t.signInRefused },
}

type FormProps = { provider: string; /** An account that needs a new password. */ known?: Connection; disabled: boolean; onConnect: (login: Login) => Promise<void> }

/** The password goes to the server and is not kept here. */
function SignInForm({ provider, known, disabled, onConnect }: FormProps) {
  const [server, setServer] = useState(known?.server ?? "")
  const [account, setAccount] = useState(known?.account ?? "")
  const [password, setPassword] = useState("")
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const id = useId()
  const texts = FORMS[provider]
  const own = provider !== "icloud"
  const ready = Boolean(account.trim() && password.trim() && (!own || server.trim()))
  async function submit(event: FormEvent) {
    event.preventDefault()
    if (busy || !ready) return
    if (own && account.includes(":")) return setError(t.nameInvalid)
    setBusy(true)
    setError(undefined)
    try {
      await onConnect({ provider, account: account.trim(), password: password.trim(), ...(own && { server: server.trim() }) })
      setPassword("")
      if (!known) setAccount("")
    } catch (reason) {
      const kind = reason instanceof ApiError ? reason.kind : "unavailable"
      setError(kind === "refused" ? texts.refused : kind === "provider" ? (own ? t.serverAway : t.providerAway) : kind === "invalid" ? (own ? t.serverInvalid : t.notSaved) : kind === "tooMany" ? t.tooManyTries : t.connectFailed)
    } finally {
      setBusy(false)
    }
  }
  return (
    <form onSubmit={submit} className="flex max-w-100 flex-col gap-3">
      {!known && own && (
        <label className="flex flex-col gap-1">
          <span className="font-medium">{t.server}</span>
          <input type="text" inputMode="url" name="server" autoComplete="off" autoCapitalize="none" spellCheck={false} placeholder="https://cloud.example.com" value={server} maxLength={300} onChange={(event) => setServer(event.target.value)} className="field h-8.5" />
        </label>
      )}
      {!known && (
        <label className="flex flex-col gap-1">
          <span className="font-medium">{texts.account}</span>
          <input type={own ? "text" : "email"} name={`${provider}-account`} autoComplete="off" autoCapitalize="none" spellCheck={false} value={account} maxLength={254} onChange={(event) => setAccount(event.target.value)} className="field h-8.5" />
        </label>
      )}
      <label className="flex flex-col gap-1">
        <span className="font-medium">{texts.password}</span>
        <input type="password" autoComplete="off" aria-describedby={id} placeholder={own ? undefined : "xxxx-xxxx-xxxx-xxxx"} value={password} maxLength={200} onChange={(event) => setPassword(event.target.value)} className="field h-8.5" />
        <span id={id} className="leading-relaxed text-mute">{texts.hint}</span>
      </label>
      {error && <p role="alert" className="text-danger">{error}</p>}
      <button type="submit" disabled={disabled || busy || !ready} className="button primary h-8.5 self-start">{busy ? t.connecting : known ? t.signIn : t.connect}</button>
    </form>
  )
}

/** Providers where the user signs in themselves, so no password comes through here. */
const GRANTED = ["googleCalendar", "microsoft365"]

type GrantProps = { provider: string; again?: boolean; disabled: boolean; store: Store; grants?: Grants; onConnected: () => void; onMessage: (text: string) => void }

function GrantButton({ provider, again, disabled, store, grants, onConnected, onMessage }: GrantProps) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const [outside, setOutside] = useState(false)
  const name = nameOf(provider)
  const approval = store.get().approvals[provider]
  async function run(step: (workspace: string, tz: string) => Promise<unknown>) {
    setBusy(true)
    setError(undefined)
    try {
      await store.grant(step)
      return true
    } catch (reason) {
      const kind = reason instanceof ApiError ? reason.kind : "unavailable"
      setError(kind === "refused" ? t.grantRefused(name) : kind === "provider" ? t.grantAway(name) : kind === "notFound" ? t.grantMissing(name) : kind === "tooMany" ? t.tooManyTries : t.connectFailed)
    } finally {
      setBusy(false)
    }
  }
  // Only once the workspace is known the way back can be finished.
  useEffect(() => {
    if (disabled || again) return
    const reason = takeGrant()
    if (reason === "finish" && grants?.finish) void run((workspace, tz) => grants.finish!(provider, workspace, tz)).then((done) => done && onConnected())
    else if (reason) setError(reason === "denied" ? (approval ? t.grantDeniedApproval : t.grantDenied) : t.grantRefused(name))
  }, [disabled])
  return (
    <div className="flex max-w-130 flex-col gap-3">
      {error && <p role="alert" className="text-danger">{error}</p>}
      {outside && !error && <p role="status" className="text-mute">{t.grantOutside}</p>}
      <button type="button" disabled={disabled || busy || !grants} onClick={() => void run((workspace) => grants!.begin(provider, workspace)).then((done) => done && setOutside(Boolean(grants?.outside)))} className="button primary h-8.5 self-start">
        {busy ? t.connecting : again ? t.signIn : t.grantStart(name)}
      </button>
      {approval && (
        <div className="mt-2 flex flex-col items-start gap-2">
          <p className="leading-relaxed text-mute">{t.approvalText(name)}</p>
          <button type="button" onClick={() => void navigator.clipboard.writeText(t.approvalMessage(name, approval)).then(() => onMessage(t.approvalCopied), () => onMessage(t.approvalNotCopied))} className="button bg-side">{t.approvalCopy}</button>
        </div>
      )}
    </div>
  )
}

const localTime = (seconds: number) => new Date(seconds * 1000).toLocaleString("sv", { timeZone: viewTz() }).replace(" ", "T").slice(0, 16)
function describeSync({ provider, state, syncedAt }: Connection) {
  if (state === "new") return t.connectionStates.new
  if (state === "signIn") return GRANTED.includes(provider) ? t.grantEnded : t.connectionStates.signIn
  const at = syncedAt ? localTime(syncedAt) : undefined
  const last = at && t.synced(dayOf(at) === dayOf(now()) ? formatTime(at) : `${format(dayOf(at), { day: "numeric", month: "short" })}, ${formatTime(at)}`)
  return [state === "unavailable" && t.connectionStates.unavailable, last].filter(Boolean).join(" ")
}

type CardProps = { connection: Connection; state: State; store: Store; grants?: Grants; online: boolean; onDisconnect: () => void; onFailed: () => void; onMessage: (text: string) => void }

function Card({ connection, state, store, grants, online, onDisconnect, onFailed, onMessage }: CardProps) {
  const { id, account, refused, unreadable } = connection
  const [syncing, setSyncing] = useState(false)
  const stopped = useRef(false)
  useEffect(() => {
    stopped.current = false
    return () => void (stopped.current = true)
  }, [])
  async function sync() {
    setSyncing(true)
    try {
      await store.command(id, { action: "sync" })
      for (let look = 0; look < LOOKS && !stopped.current; look++) {
        await new Promise((resolve) => setTimeout(resolve, LOOK_MS))
        await store.refresh()
        const next = store.get().connections.find((other) => other.id === id)
        if (!next || next.syncedAt !== connection.syncedAt || next.state !== connection.state) return
      }
      if (!stopped.current) onMessage(t.syncLate)
    } catch {
      onFailed()
    } finally {
      setSyncing(false)
    }
  }
  const offered = connection.calendars ?? []
  return (
    <section aria-label={`${nameOf(connection.provider)}, ${account}`} className="flex flex-col gap-3 border-t border-line py-5">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h3 className="font-semibold">{account}</h3>
          {connection.server && <p className="truncate text-mute">{connection.server.replace(/^https:\/\/|\/$/g, "")}</p>}
          <p role="status" className={connection.state === "signIn" ? "text-danger" : "text-mute"}>{syncing ? t.syncing : describeSync(connection)}</p>
          {unreadable > 0 && <p className="text-mute">{t.unreadable(unreadable)}</p>}
        </div>
        {connection.state !== "signIn" && <button type="button" disabled={!online || syncing} onClick={() => void sync()} className="button shrink-0 bg-side">{t.syncNow}</button>}
        <button type="button" disabled={!online} onClick={onDisconnect} className="button shrink-0 bg-side text-danger">{t.disconnect}</button>
      </div>
      {offered.length > 0 && (
        <fieldset disabled={!online} className="min-w-0">
          <legend className="font-medium">{t.calendarsHere}</legend>
          <p className="mb-1.5 max-w-130 leading-relaxed text-mute">{t.calendarsHereText}</p>
          <CalendarSwitches connection={connection} store={store} online={online} onMessage={onMessage} />
        </fieldset>
      )}
      {connection.state === "signIn" && (GRANTED.includes(connection.provider)
        ? <GrantButton again provider={connection.provider} disabled={!online} store={store} grants={grants} onConnected={() => {}} onMessage={onMessage} />
        : <SignInForm provider={connection.provider} known={connection} disabled={!online} onConnect={(login) => store.connect(login)} />)}
      {refused.length > 0 && (
        <div className="flex flex-col gap-2 rounded-[10px] bg-side p-3">
          <p>{t.refusedByProvider(refused.length)}</p>
          <ul className="flex flex-col gap-1">
            {refused.map((event) => (
              <li key={event} className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate font-medium">{state.events.get(event)?.title || t.untitled}</span>
                <button type="button" disabled={!online} aria-label={`${t.discard}: ${state.events.get(event)?.title || t.untitled}`} onClick={() => void store.command(id, { action: "discard", event }).catch(onFailed)} className="button">{t.discard}</button>
              </li>
            ))}
          </ul>
          <button type="button" disabled={!online || syncing} onClick={() => void sync()} className="button self-start bg-paper">{t.retry}</button>
        </div>
      )}
    </section>
  )
}

type Props = { provider: string; state: State; store: Store; grants?: Grants; /** How to get the credentials. */ guide: ReactNode; onMessage: (text: string) => void }

export function Connections({ provider, state, store, grants, guide, onMessage }: Props) {
  const online = state.status === "ready"
  // Someone who comes back from the provider sees how it ends, also next to other accounts.
  const [adding, setAdding] = useState(isGranted)
  const [leaving, setLeaving] = useState<Connection>()
  /** The provider did not take all copies back, so the user decides. */
  const [left, setLeft] = useState(false)
  const [busy, setBusy] = useState(false)
  // Stays filled while the dialog fades out.
  const shown = useRef<Connection>(undefined)
  if (leaving) shown.current = leaving
  const failed = () => onMessage(t.connectFailed)
  useEffect(() => void store.refresh(), [store])
  const connections = state.connections.filter((one) => one.provider === provider)
  const title = t.connectTo(nameOf(provider))
  const policy = state.privacy[lang] ?? state.privacy.en ?? Object.values(state.privacy)[0]
  async function disconnect(connection: Connection, anyway: boolean) {
    setBusy(true)
    try {
      await store.disconnect(connection.id, anyway)
      onMessage(t.disconnected)
      setLeaving(undefined)
    } catch (reason) {
      if (reason instanceof ApiError && reason.kind === "left") return setLeft(true)
      failed()
      setLeaving(undefined)
    } finally {
      setBusy(false)
    }
  }
  return (
    <>
      {connections.map((connection) => <Card key={connection.id} connection={connection} state={state} store={store} grants={grants} online={online} onDisconnect={() => {
        setLeft(false)
        setLeaving(connection)
      }} onFailed={failed} onMessage={onMessage} />)}
      <section aria-label={title} className="border-t border-line py-5">
        {adding || !connections.length ? (
          <>
            <h3 className="mb-3 font-semibold">{title}</h3>
            {!online && <p className="mb-3 text-mute">{t.deleteAccountOffline}</p>}
            {guide}
            {policy && <p className="mb-5 max-w-130 leading-relaxed text-mute">{t.connectPrivacy} <a href={policy} target="_blank" rel="noopener noreferrer" onClick={(event) => openPolicy(event, policy)} className="underline underline-offset-2 hover:text-ink">{t.privacyPolicy}</a></p>}
            {GRANTED.includes(provider) ? (
              <GrantButton provider={provider} disabled={!online} store={store} grants={grants} onMessage={onMessage} onConnected={() => {
                setAdding(false)
                onMessage(t.connected(nameOf(provider)))
              }} />
            ) : (
              <SignInForm
                provider={provider}
                disabled={!online}
                onConnect={async (login) => {
                  await store.connect(login)
                  setAdding(false)
                  onMessage(t.connected(nameOf(provider)))
                }}
              />
            )}
          </>
        ) : <button type="button" onClick={() => setAdding(true)} className="button bg-side">{t.connectAnother}</button>}
      </section>
      <AlertDialog open={leaving !== undefined} onOpenChange={(open) => !open && !busy && setLeaving(undefined)}>
        <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
        <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-100 max-w-[calc(100vw-2rem)] p-5">
          <AlertDialogTitle className="text-[15px] font-semibold">{t.disconnectNamed(shown.current?.account ?? "")}</AlertDialogTitle>
          <AlertDialogDescription className="mt-1 mb-4 text-mute">{left ? t.copiesLeft : t.disconnectText}</AlertDialogDescription>
          <div className="flex justify-end gap-1.5">
            <AlertDialogClose disabled={busy} className="button">{t.cancel}</AlertDialogClose>
            {/* Stays focusable, so the answer finds the user here. */}
            <button type="button" aria-disabled={busy} onClick={() => !busy && void disconnect(shown.current!, left)} className="button text-danger">{busy ? t.disconnecting : left ? t.disconnectAnyway : t.disconnect}</button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
