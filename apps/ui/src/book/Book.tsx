import { type ReactNode, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react"
import type { Ticket } from "../booking/api"
import { copyLink, inTz, longDay, w } from "../booking/words"
import { formatTime, t } from "../i18n"
import { Icon } from "../parts/icons"
import { cityOf } from "../zones"
import { brandOf, type PublicApi, type Range, type Trouble, type Where } from "./api"
import { type Brand, Card } from "./Card"
import { asSent, type Brought, Companions, filled, toBrought, wrongCompanion } from "./Companions"
import { isSafe } from "./links"
import { Heading, kindOf, Picker, troubleText } from "./Picker"
import { Slots } from "./Slots"
import { Summary } from "./Summary"
import { linkTo, useWay } from "./way"

type Leave = (url: string) => void
export function Book({ api, leave = (url) => location.assign(url) }: { api: PublicApi; leave?: Leave }) {
  const way = useWay()
  const { address } = useSyncExternalStore(way.subscribe, way.now)
  const [path, key] = address.split("#")
  const [, , handle, slug] = path.split("/")
  if (key) return <Manage key={key} api={api} secret={key} />
  if (!handle) return <NotFound />
  return slug ? <Pick key={`${handle}/${slug}`} api={api} handle={handle} slug={slug} leave={leave} /> : <Offers key={handle} api={api} handle={handle} />
}

function Frame({ title, ...card }: { title?: string; brand?: Brand; wide?: boolean; children: ReactNode }) {
  const { inside } = useWay()
  useEffect(() => {
    if (!inside) document.title = [title, t.app].filter(Boolean).join(" · ")
  }, [title])
  return inside ? <Card {...card} /> : (
    <div className="h-full overflow-y-auto bg-side px-4 py-6 text-[14px] sm:py-14">
      <Card {...card} />
    </div>
  )
}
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

function Offers({ api, handle }: { api: PublicApi; handle: string }) {
  const way = useWay()
  const { value: page, trouble, retry } = useLoaded(() => api.page(handle))
  if (trouble) return <Failed kind={trouble} onRetry={retry} />
  if (!page) return <Frame><p className="text-mute">{w.loading}</p></Frame>
  return (
    <Frame title={w.bookWith(page.name)} brand={brandOf(handle, page.brand, way.site)}>
      <Heading>{w.bookWith(page.name)}</Heading>
      <p className="mt-1.5 mb-6 text-mute">{page.offers.length ? w.choose : w.nobody}</p>
      <ul className="flex flex-col gap-2.5">
        {page.offers.map((offer) => (
          <li key={offer.slug}>
            <a {...linkTo(way, `/b/${handle}/${offer.slug}`)} className="block rounded-xl border border-line p-4 hover:border-ink">
              <span className="flex items-baseline gap-3"><span className="min-w-0 flex-1 basis-1/2 text-[15px] font-semibold wrap-anywhere">{offer.title}</span><span className="text-right text-mute">{(offer.lengths.length ? offer.lengths : [offer.minutes]).map((n) => w.minutes(n)).join(", ")}</span></span>
              {offer.description && <span className="mt-1 line-clamp-2 text-mute wrap-anywhere">{offer.description}</span>}
            </a>
          </li>
        ))}
      </ul>
    </Frame>
  )
}

function Pick({ api, handle, slug, leave }: { api: PublicApi; handle: string; slug: string; leave: Leave }) {
  const way = useWay()
  const [missing, setMissing] = useState(false)
  const [title, setTitle] = useState<string>()
  const [brand, setBrand] = useState<Brand>()
  // In the history, so that going back leads to the times and not away.
  const { address, start, minutes } = useSyncExternalStore(way.subscribe, way.now)
  const [secret] = useState(newKey)
  const first = useRef<string>(undefined)
  const load = useCallback(
    (range: Range, minutes?: number, where?: Where) =>
      api.free(handle, slug, range, minutes, where).then(
        (free) => {
          setBrand(brandOf(handle, free.brand, way.site))
          return free
        },
        (error) => {
          if (kindOf(error) === "notFound") setMissing(true)
          throw error
        },
      ),
    [api, handle, slug, way],
  )
  if (missing) return <NotFound />
  return (
    <Frame wide title={title} brand={brand}>
      <Picker
        load={load} start={start} length={minutes} onTitle={setTitle} host={way.only ? undefined : linkTo(way, `/b/${handle}`)} onBack={way.back}
        onStart={(slot, minutes) => way.go({ address, start: slot, minutes })}
        onBook={async (visitor, choices, where) => {
          first.current ??= where
          const { key, ticket } = await api.book(handle, slug, start!, visitor, choices, secret)
          // Going back must not lead to a form that books once more.
          // After a lost answer the first try may have worked, with another time, length or place.
          const elsewhere = first.current !== where && (where ? ticket.location !== where : ticket.location === first.current)
          const other = Date.parse(ticket.start) !== Date.parse(start!) || Date.parse(ticket.end) - Date.parse(ticket.start) !== choices.minutes! * 60_000 || elsewhere
          way.go({ address: `/b#${key}`, other }, true)
          // Without a mail this page is all the visitor has.
          if (ticket.mail && !other && isSafe(ticket.redirect)) leave(ticket.redirect)
        }}
      />
    </Frame>
  )
}

/** The provider makes the link of a call within seconds. After the last look, the mail has it. */
const LOOKS = [3000, 3000, 5000, 10_000, 20_000, 40_000]

function Manage({ api, secret }: { api: PublicApi; secret: string }) {
  const way = useWay()
  const { value: ticket, trouble, set, retry } = useLoaded(() => api.show(secret))
  const [mode, setMode] = useState<"move" | "cancel" | "bring">()
  const [slot, setSlot] = useState<string>()
  const head = useRef<HTMLHeadingElement>(null)
  const [tz, setTz] = useState<string>()
  const [reason, setReason] = useState("")
  const [people, setPeople] = useState<Brought[]>([])
  const [wrong, setWrong] = useState<string>()
  const form = useRef<HTMLFormElement>(null)
  const [notice, setNotice] = useState<string | undefined>(() => (way.now().other ? w.bookedBefore : undefined))
  const [busy, setBusy] = useState(false)
  const [round, setRound] = useState(0)
  const [copied, setCopied] = useState<string>()
  const load = useCallback((range: Range) => api.slots(secret, range), [api, secret])
  useEffect(() => head.current?.focus(), [mode, slot])
  const [looks, setLooks] = useState(0)
  const waits = ticket?.status === "accepted" && Boolean(ticket.call) && !mode && !busy
  useEffect(() => {
    if (!waits || looks >= LOOKS.length) return
    let live = true
    const timer = setTimeout(() => {
      const next = () => live && setLooks(looks + 1)
      api.show(secret).then((fresh) => {
        if (live) set(fresh)
        next()
      }, next)
    }, LOOKS[looks])
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [waits, looks])
  if (trouble) return <Failed kind={trouble} onRetry={retry} />
  if (!ticket) return <Frame><p className="text-mute">{w.loading}</p></Frame>
  const zone = tz ?? ticket.visitor.tz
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
      setNotice(kind === "refused" ? w.askHost(ticket!.host) : kind === "taken" && mode !== "move" ? w.changedMeanwhile : troubleText(kind))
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
  function bring() {
    const all = filled(people)
    const found = wrongCompanion(all, ticket!.visitor.email)
    setWrong(found?.[0])
    setNotice(found?.[1])
    if (found) return form.current?.querySelector<HTMLElement>(`[name="${found[0]}"]`)?.focus()
    void change(() => api.bring(secret, asSent(all)))
  }
  const brought = ticket.visitor.companions ?? []
  return (
    <Frame wide={mode === "move"} title={title} brand={brandOf(ticket.handle, ticket.brand, way.site)}>
      <Summary ticket={ticket} zone={zone} title={title} over={over} />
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
      ) : mode === "bring" ? (
        <form
          ref={form}
          noValidate
          onSubmit={(event) => {
            event.preventDefault()
            bring()
          }}
        >
          <h2 ref={head} tabIndex={-1} className="text-[15px] font-semibold outline-0">{w.bringTitle}</h2>
          <p className="mb-3 text-mute">{ticket.status === "accepted" ? w.bringText : w.bringLater}</p>
          <Companions all={people} most={ticket.companions} wrong={wrong} onChange={setPeople} />
          <div className="mt-4 flex gap-2"><button type="button" onClick={() => { setMode(undefined); setNotice(undefined) }} className="button h-10">{w.back}</button><button type="submit" disabled={busy} className="button primary h-10 px-5">{w.bringSave}</button></div>
        </form>
      ) : isOpen(ticket) ? (
        <>
          <div className="flex flex-wrap gap-2">
            {ticket.slug && <button type="button" onClick={() => setMode("move")} className="button h-10 bg-side">{w.move}</button>}
            {(ticket.companions > 0 || brought.length > 0) && <button type="button" onClick={() => { setPeople(toBrought(brought)); setWrong(undefined); setMode("bring") }} className="button h-10 bg-side">{w.bring}</button>}
            <button type="button" onClick={() => setMode("cancel")} className="button h-10 bg-side">{w.cancelBooking}</button>
          </div>
          <div className="mt-6 border-t border-line pt-4">
            <p className="leading-relaxed">{ticket.mail ? w.keepMail(ticket.visitor.email) : way.inside ? w.keepLink : w.keep}</p>
            <button type="button" onClick={() => void copyLink(`${way.site || location.origin}/b#${secret}`, setCopied)} className="button mt-2 -ml-3"><Icon name="copy" />{w.copyLink}</button>
            <span role="status" className="ml-2 text-mute">{copied}</span>
          </div>
        </>
      ) : (!counts || over) && ticket.slug && <a {...linkTo(way, `/b/${ticket.handle}/${ticket.slug}`)} className="button primary inline-flex h-10">{w.again}</a>}
    </Frame>
  )
}
