import { type ReactNode, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react"
import type { Shown, Ticket } from "../booking/api"
import { copyLink, inTz, longDay, w } from "../booking/words"
import { formatTime, locale, t } from "../i18n"
import { Icon, type IconName } from "../parts/icons"
import { cityOf } from "../zones"
import { type PublicApi, PublicError, type Range, type Trouble } from "./api"
import { icsOf } from "./ics"
import { Slots } from "./Slots"

const ownZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone
export const troubleText = (kind: Trouble) => ({ notFound: w.notFoundText, taken: w.taken, refused: w.failed, tooMany: w.tooMany, invalid: w.failed, unreachable: w.unreachable })[kind]
const kindOf = (error: unknown): Trouble => (error instanceof PublicError ? error.kind : "unreachable")

const subscribe = (listener: () => void) => {
  for (const name of ["popstate", "hashchange", "moved"]) addEventListener(name, listener)
  return () => ["popstate", "hashchange", "moved"].forEach((name) => removeEventListener(name, listener))
}
function go(to: string, replace = false, state: { other?: boolean } | null = null) {
  history[replace ? "replaceState" : "pushState"](state, "", to)
  dispatchEvent(new Event("moved"))
}

/** /b/<handle>, /b/<handle>/<type>, and /b#<secret> for a booking. What follows the # never reaches a server by itself. */
export function Book({ api }: { api: PublicApi }) {
  const address = useSyncExternalStore(subscribe, () => location.pathname + location.hash)
  const [path, key] = address.split("#")
  const [, , handle, slug] = path.split("/")
  if (key) return <Manage key={key} api={api} secret={key} />
  if (!handle) return <NotFound />
  return slug ? <Pick key={`${handle}/${slug}`} api={api} handle={handle} slug={slug} /> : <Offers key={handle} api={api} handle={handle} />
}

function Frame({ title, wide, children }: { title?: string; wide?: boolean; children: ReactNode }) {
  useEffect(() => {
    document.title = [title, t.app].filter(Boolean).join(" · ")
  }, [title])
  return (
    <div className="h-full overflow-y-auto bg-side px-4 py-6 text-[14px] sm:py-14">
      <main className={`@container mx-auto rounded-2xl border border-line bg-paper p-6 sm:p-8 ${wide ? "max-w-240" : "max-w-130"}`}>{children}</main>
      <footer className="pt-5 text-center text-mute"><a href="/" className="rounded-sm hover:text-ink">{t.app}</a></footer>
    </div>
  )
}
const Heading = ({ children }: { children: ReactNode }) => <h1 className="text-2xl font-semibold tracking-tight text-balance wrap-anywhere">{children}</h1>
const NotFound = () => <Frame title={w.notFound}><Heading>{w.notFound}</Heading><p className="mt-2 text-mute">{w.notFoundText}</p></Frame>

function Failed({ kind, onRetry }: { kind: Trouble; onRetry: () => void }) {
  if (kind === "notFound" || kind === "invalid") return <NotFound />
  return <Frame><p role="alert">{troubleText(kind)}</p><button type="button" onClick={onRetry} className="button mt-4 bg-side">{w.retry}</button></Frame>
}

/** The secret of a booking, which the server only keeps as a hash. */
const newKey = () => Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) => byte.toString(16).padStart(2, "0")).join("")

/** Reads once, and again on demand. */
function useLoaded<T>(load: () => Promise<T>) {
  const [state, setState] = useState<{ value?: T; trouble?: Trouble }>({})
  const [round, setRound] = useState(0)
  useEffect(() => {
    let live = true
    load().then((value) => live && setState({ value }), (error) => live && setState({ trouble: kindOf(error) }))
    return () => void (live = false)
  }, [round])
  return { ...state, set: (value: T) => setState({ value }), retry: () => setRound(round + 1) }
}

const Fact = ({ icon, children }: { icon: IconName; children: ReactNode }) => <li className="flex items-start gap-2.5"><span className="mt-0.5 text-mute"><Icon name={icon} /></span><span className="min-w-0 wrap-anywhere">{children}</span></li>
const placeFact = (offer: Shown) => (offer.online ? <Fact icon="video">{w.online}</Fact> : offer.location && <Fact icon="pin">{offer.location}</Fact>)

function Offers({ api, handle }: { api: PublicApi; handle: string }) {
  const { value: page, trouble, retry } = useLoaded(() => api.page(handle))
  if (trouble) return <Failed kind={trouble} onRetry={retry} />
  if (!page) return <Frame><p className="text-mute">{w.loading}</p></Frame>
  return (
    <Frame title={w.bookWith(page.name)}>
      <Heading>{w.bookWith(page.name)}</Heading>
      <p className="mt-1.5 mb-6 text-mute">{page.offers.length ? w.choose : w.nobody}</p>
      <ul className="flex flex-col gap-2.5">
        {page.offers.map((offer) => (
          <li key={offer.slug}>
            <a
              href={`/b/${handle}/${offer.slug}`} className="block rounded-xl border border-line p-4 hover:border-ink"
              onClick={(event) => {
                if (event.metaKey || event.ctrlKey || event.shiftKey) return
                event.preventDefault()
                go(`/b/${handle}/${offer.slug}`)
              }}
            >
              <span className="flex items-baseline gap-3"><span className="min-w-0 flex-1 text-[15px] font-semibold wrap-anywhere">{offer.title}</span><span className="shrink-0 text-mute">{w.minutes(offer.minutes)}</span></span>
              {offer.description && <span className="mt-1 line-clamp-2 text-mute wrap-anywhere">{offer.description}</span>}
            </a>
          </li>
        ))}
      </ul>
    </Frame>
  )
}

function Pick({ api, handle, slug }: { api: PublicApi; handle: string; slug: string }) {
  const [about, setAbout] = useState<{ name: string; offer: Shown }>()
  const [missing, setMissing] = useState(false)
  const [tz, setTz] = useState(ownZone)
  // In the history, so that going back leads to the times and not away.
  const [start, setStart] = useState<string | undefined>(() => history.state?.start)
  const [secret] = useState(newKey)
  const [wrong, setWrong] = useState<"name" | "email">()
  const [round, setRound] = useState(0)
  const [notice, setNotice] = useState<string>()
  // Outlives the form, so nothing has to be typed twice when a time is taken.
  const [visitor, setVisitor] = useState({ name: "", email: "", notes: "" })
  const [busy, setBusy] = useState(false)
  const form = useRef<HTMLHeadingElement>(null)
  const load = useCallback(
    async (range: Range) => {
      try {
        const { slots, ...rest } = await api.free(handle, slug, range)
        setAbout(rest)
        return slots
      } catch (error) {
        if (kindOf(error) === "notFound") setMissing(true)
        throw error
      }
    },
    [api, handle, slug],
  )
  useEffect(() => form.current?.focus(), [start])
  useEffect(() => {
    const back = () => setStart(history.state?.start)
    addEventListener("popstate", back)
    return () => removeEventListener("popstate", back)
  }, [])
  if (missing) return <NotFound />

  async function book() {
    const missing = !visitor.name.trim() ? "name" : !/^\S+@\S+\.\S+$/.test(visitor.email.trim()) ? "email" : undefined
    setWrong(missing)
    if (missing) {
      setNotice(missing === "name" ? w.nameMissing : w.emailWrong)
      return document.querySelector<HTMLInputElement>(`input[name=${missing}]`)?.focus()
    }
    setBusy(true)
    setNotice(undefined)
    try {
      const { key, ticket } = await api.book(handle, slug, start!, { name: visitor.name.trim(), email: visitor.email.trim(), notes: visitor.notes.trim(), tz, lang: locale }, secret)
      // Going back must not lead to a form that books once more.
      // After a lost answer the first try may have worked, with another time.
      go(`/b#${key}`, true, { other: Date.parse(ticket.start) !== Date.parse(start!) })
    } catch (error) {
      const kind = kindOf(error)
      setNotice(kind === "invalid" ? w.checkInput : kind === "unreachable" ? w.noAnswer : troubleText(kind))
      if (kind === "taken") {
        history.back()
        setRound(round + 1)
      }
      setBusy(false)
    }
  }
  const field = "h-10 w-full rounded-[9px] border border-edge/60 bg-paper px-3 focus-visible:border-ink focus-visible:outline-0"
  return (
    <Frame wide title={about && `${about.offer.title}, ${about.name}`}>
      <div className="grid gap-8 @3xl:grid-cols-[15rem_minmax(0,1fr)]">
        <header>
          {about && (
            <>
              <a
                href={`/b/${handle}`} className="mb-1 inline-block rounded-sm text-mute hover:text-ink"
                onClick={(event) => {
                  event.preventDefault()
                  go(`/b/${handle}`)
                }}
              >
                {about.name}
              </a>
              <Heading>{about.offer.title}</Heading>
              <ul className="mt-4 flex flex-col gap-2">
                <Fact icon="clock">{w.minutes(about.offer.minutes)}</Fact>
                {placeFact(about.offer)}
                {about.offer.confirm && <Fact icon="check">{w.needsYes(about.name)}</Fact>}
                {start && <Fact icon="calendar"><strong className="font-semibold">{longDay(inTz(start, tz))}<br />{formatTime(inTz(start, tz))} <span className="font-normal text-mute">({cityOf(tz)})</span></strong></Fact>}
              </ul>
              {about.offer.description && <p className="mt-4 leading-relaxed whitespace-pre-wrap wrap-anywhere text-mute">{about.offer.description}</p>}
            </>
          )}
        </header>
        <div className="@container min-w-0">
          {notice && !start && <p role="alert" className="mb-4 text-danger">{notice}</p>}
          <div hidden={start !== undefined}>
            <Slots
              tz={tz} onTz={setTz} load={load} round={round}
              onPick={(slot) => {
                setNotice(undefined)
                history.pushState({ start: slot }, "")
                setStart(slot)
              }}
            />
          </div>
          {start && about && (
            <form
              noValidate className="max-w-100"
              onSubmit={(event) => {
                event.preventDefault()
                if (!busy) void book()
              }}
            >
              <h2 ref={form} tabIndex={-1} className="sr-only">{`${longDay(inTz(start, tz))}, ${formatTime(inTz(start, tz))}`}</h2>
              <label className="mb-4 block"><span className="mb-1 block font-medium">{w.yourName}</span><input name="name" autoComplete="name" required aria-invalid={wrong === "name"} value={visitor.name} maxLength={100} onChange={(event) => setVisitor({ ...visitor, name: event.target.value })} className={field} /></label>
              <label className="mb-4 block"><span className="mb-1 block font-medium">{w.yourEmail}</span><input name="email" type="email" autoComplete="email" required aria-invalid={wrong === "email"} value={visitor.email} maxLength={254} onChange={(event) => setVisitor({ ...visitor, email: event.target.value })} className={field} /></label>
              <label className="block"><span className="mb-1 block font-medium">{w.message}</span><textarea rows={4} value={visitor.notes} maxLength={2000} onChange={(event) => setVisitor({ ...visitor, notes: event.target.value })} className={`${field} h-auto resize-none py-2`} /></label>
              <p className="mt-2 text-mute">{w.privacy(about.name)}</p>
              {notice && <p role="alert" className="mt-3 text-danger">{notice}</p>}
              <div className="mt-5 flex gap-2">
                <button type="button" onClick={() => history.back()} className="button h-10">{w.back}</button>
                <button type="submit" disabled={busy} className="button primary h-10 px-5">{busy ? w.booking : about.offer.confirm ? w.ask : w.book}</button>
              </div>
            </form>
          )}
        </div>
      </div>
    </Frame>
  )
}

function Manage({ api, secret }: { api: PublicApi; secret: string }) {
  const { value: ticket, trouble, set, retry } = useLoaded(() => api.show(secret))
  const [mode, setMode] = useState<"move" | "cancel">()
  const [slot, setSlot] = useState<string>()
  const head = useRef<HTMLHeadingElement>(null)
  const [tz, setTz] = useState<string>()
  const [reason, setReason] = useState("")
  const [notice, setNotice] = useState<string | undefined>(() => (history.state?.other ? w.bookedBefore : undefined))
  const [busy, setBusy] = useState(false)
  const [round, setRound] = useState(0)
  const [copied, setCopied] = useState<string>()
  const load = useCallback((range: Range) => api.slots(secret, range), [api, secret])
  useEffect(() => head.current?.focus(), [mode, slot])
  if (trouble) return <Failed kind={trouble} onRetry={retry} />
  if (!ticket) return <Frame><p className="text-mute">{w.loading}</p></Frame>
  const zone = tz ?? ticket.visitor.tz
  const [start, end] = [inTz(ticket.start, zone), inTz(ticket.end, zone)]
  const over = Date.parse(ticket.end) <= Date.now()
  const isOpen = ({ status, start }: Ticket) => (status === "accepted" || status === "pending") && Date.parse(start) > Date.now()
  const counts = ticket.status === "accepted" || ticket.status === "pending"
  const title = { accepted: over ? w.over : w.done, pending: over ? w.over : w.asked, declined: w.wasDeclined, cancelled: w.wasCancelled }[ticket.status]
  async function change(what: () => Promise<Ticket>) {
    if (busy) return
    setBusy(true)
    setNotice(undefined)
    try {
      set(await what())
      setMode(undefined)
    } catch (error) {
      const kind = kindOf(error)
      setNotice(kind === "refused" ? w.askHost(ticket!.host) : kind === "taken" && mode === "cancel" ? w.changedMeanwhile : troubleText(kind))
      setRound(round + 1)
      if (kind === "refused" || mode === "cancel") setMode(undefined)
      // Perhaps the other side changed it at the same time.
      await api.show(secret).then((fresh) => {
        set(fresh)
        if (!isOpen(fresh)) setMode(undefined)
      }, () => {})
    } finally {
      setSlot(undefined)
      setBusy(false)
    }
  }
  function download() {
    const url = URL.createObjectURL(new Blob([icsOf(ticket!)], { type: "text/calendar" }))
    Object.assign(document.createElement("a"), { href: url, download: "booking.ics" }).click()
    setTimeout(() => URL.revokeObjectURL(url), 60_000)
  }
  const link = /^https?:\/\/\S+$/.test(ticket.location)
  return (
    <Frame wide={mode === "move"} title={title}>
      <div role="status"><Heading>{title}</Heading></div>
      {ticket.status === "pending" && !over && <p className="mt-1.5 text-mute">{ticket.mail ? w.askedMail(ticket.host) : w.askedText(ticket.host)}</p>}
      {ticket.reason && !counts && <p className="mt-1.5 whitespace-pre-wrap wrap-anywhere">{ticket.reason}</p>}
      <ul className={`my-6 flex flex-col gap-2.5 rounded-xl bg-side p-4 ${counts ? "" : "text-mute line-through"}`}>
        <Fact icon="calendar"><strong className="font-semibold">{longDay(start)}</strong></Fact>
        <Fact icon="clock">{formatTime(start)}–{formatTime(end)} <span className="text-mute">({cityOf(zone)})</span></Fact>
        <Fact icon="user">{ticket.title}, {ticket.host}</Fact>
        {ticket.location && <Fact icon={link ? "video" : "pin"}>{link ? <a href={ticket.location} target="_blank" rel="noopener noreferrer" className="underline underline-offset-2">{ticket.location}</a> : ticket.location}</Fact>}
      </ul>
      {notice && <p role="alert" className="mb-4 text-danger">{notice}</p>}
      {mode === "move" && slot ? (
        <>
          <h2 ref={head} tabIndex={-1} className="text-[15px] font-semibold outline-0">{w.moveQuestion}</h2>
          <p className="mt-1">{longDay(inTz(slot, zone))}, {formatTime(inTz(slot, zone))} <span className="text-mute">({cityOf(zone)})</span></p>
          {ticket.confirm && <p className="mt-1 text-mute">{w.moveNeedsYes(ticket.host)}</p>}
          <div className="mt-4 flex gap-2"><button type="button" onClick={() => setSlot(undefined)} className="button h-10">{w.back}</button><button type="button" disabled={busy} onClick={() => void change(() => api.move(secret, slot))} className="button primary h-10 px-5">{w.moveHere}</button></div>
        </>
      ) : mode === "move" ? (
        <>
          <div className="mb-4 flex items-center gap-3"><h2 ref={head} tabIndex={-1} className="flex-1 text-[15px] font-semibold outline-0">{w.moveTitle}</h2><button type="button" onClick={() => setMode(undefined)} className="button bg-side">{w.keepTime}</button></div>
          <Slots tz={zone} onTz={setTz} load={load} round={round} onPick={setSlot} />
        </>
      ) : mode === "cancel" ? (
        <form
          onSubmit={(event) => {
            event.preventDefault()
            void change(() => api.cancel(secret, reason))
          }}
        >
          <h2 ref={head} tabIndex={-1} className="text-[15px] font-semibold outline-0">{w.cancelTitle}</h2>
          <p className="mb-3 text-mute">{w.cancelText}</p>
          <label className="block"><span className="mb-1 block font-medium">{w.message}</span><textarea rows={3} value={reason} maxLength={1000} onChange={(event) => setReason(event.target.value)} className="field h-auto resize-none py-2" /></label>
          <div className="mt-4 flex gap-2"><button type="button" onClick={() => setMode(undefined)} className="button h-10">{w.back}</button><button type="submit" disabled={busy} className="button primary h-10 px-5">{w.cancelBooking}</button></div>
        </form>
      ) : isOpen(ticket) ? (
        <>
          <div className="flex flex-wrap gap-2">
            {ticket.status === "accepted" && <button type="button" onClick={download} className="button primary h-10">{w.file}</button>}
            {ticket.slug && <button type="button" onClick={() => setMode("move")} className="button h-10 bg-side">{w.move}</button>}
            <button type="button" onClick={() => setMode("cancel")} className="button h-10 bg-side">{w.cancelBooking}</button>
          </div>
          <div className="mt-6 border-t border-line pt-4">
            <p className="leading-relaxed">{ticket.mail ? w.keepMail(ticket.visitor.email) : w.keep}</p>
            <button type="button" onClick={() => void copyLink(location.href, setCopied)} className="button mt-2 -ml-3"><Icon name="copy" />{w.copyLink}</button>
            <span role="status" className="ml-2 text-mute">{copied}</span>
          </div>
        </>
      ) : (!counts || over) && ticket.slug && <a href={`/b/${ticket.handle}/${ticket.slug}`} className="button primary inline-flex h-10">{w.again}</a>}
    </Frame>
  )
}
