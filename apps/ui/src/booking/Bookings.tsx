import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { useCallback, useEffect, useRef, useState } from "react"
import { ApiError, type Failure } from "../api"
import { viewTz } from "../dates"
import { formatTime, locale } from "../i18n"
import { Sign, signOfPlace } from "../parts/brands"
import { Icon, type IconName } from "../parts/icons"
import { type BookingRoute, BOOKING_TABS, type BookingTab, type OfferSection } from "../route"
import type { State, Store } from "../store"
import type { Booking, BookingCommand, Setup } from "./api"
import { isSlug, slugOf } from "./hours"
import { OfferEditor } from "./OfferEditor"
import { Offers } from "./Offers"
import { PageForm } from "./PageForm"
import { Schedules } from "./Schedules"
import { inTz, longDay, w } from "./words"

/** What an agreement is answered with. */
const AGREED = "✓"
type Where = { tab: BookingTab; item?: string; section?: OfferSection }
/** Resolves to what went wrong. */
export type Run = (command: BookingCommand) => Promise<Failure | undefined>
export type Part = { setup: Setup; state: State; /** The calendar new events go to. */ home?: string; run: Run; item?: string; onItem: (id?: string, /** Nothing is left to save there. */ done?: boolean) => void; /** Another page of the same area. */ onGo: (to: Where, done?: boolean) => void; preview: Store["preview"]; onMessage: (text: string) => void; confirm: (title: string, text: string, label?: string) => Promise<boolean> }

type Props = { state: State; home?: string; store: Store; route: BookingRoute; /** Suggested for the page. */ name?: string; onRoute: (to: Where, /** Nothing is left to save there. */ done?: boolean) => void } & Pick<Part, "onMessage" | "confirm">

const ICONS: Record<BookingTab, IconName> = { offers: "link", list: "calendar", hours: "clock", page: "zone" }

export function Bookings({ state, home, store, route, name, onRoute, onMessage, confirm }: Props) {
  const [setup, setSetup] = useState<Setup>()
  const [failed, setFailed] = useState(false)
  const [again, setAgain] = useState(0)
  const online = state.status === "ready"
  const { tab } = route
  // The events change with every booking, also with those someone else just made.
  useEffect(() => {
    let current = true
    if (online) {
      store.booking().then(
        (next) => {
          if (!current) return
          setSetup(next)
          setFailed(false)
        },
        () => current && setFailed(true),
      )
    }
    return () => void (current = false)
  }, [store, online, state.events, state.requests, again])

  const run = useCallback<Run>(
    async (command) => {
      try {
        setSetup(await store.booking(command))
        setFailed(false)
      } catch (error) {
        // Someone else changed it, so what is shown here is old.
        if (error instanceof ApiError && error.kind === "refused") setAgain((again) => again + 1)
        return error instanceof ApiError ? error.kind : "unavailable"
      }
    },
    [store],
  )
  const preview = useCallback<Store["preview"]>((offer, range) => store.preview(offer, range), [store])
  // One that is gone, or from an old link, shows the list.
  const found = setup && [{ id: "new" }, ...(tab === "offers" ? setup.offers : setup.schedules)].find(({ id }) => id === route.item)?.id
  // An open editor stays when its booking type is deleted elsewhere, and when a new one gets its address.
  const editor = useRef<{ item: string; key: number }>(undefined)
  const count = useRef(0)
  if (tab !== "offers" || !route.item) editor.current = undefined
  else if (found && editor.current?.item !== found) editor.current = { item: found, key: ++count.current }
  const item = found ?? (route.item === editor.current?.item ? route.item : undefined)
  const part: Part | undefined = setup && { setup, state, home, run, item, onItem: (id, done) => onRoute({ tab, item: id }, done), onGo: onRoute, preview, onMessage, confirm }
  const editing = part?.setup.page && tab === "offers" && item
  return (
    <>
      {/* Hidden instead of gone, so that what was typed is still there once the server is back. */}
      {editing && <div hidden={!online} className="contents"><OfferEditor key={editor.current?.key} {...part} onCreated={(id) => void (editor.current = { item: id, key: count.current })} section={route.section ?? "setup"} /></div>}
      {!(editing && online) && <>
      <nav aria-label={w.area} className={`${setup?.page ? "" : "phone:hidden"} flex w-59 shrink-0 flex-col gap-0.5 border-r border-line bg-side px-3.5 py-3 phone:w-auto phone:flex-row phone:gap-1 phone:overflow-x-auto phone:border-r-0 phone:border-b phone:px-2 phone:py-2 phone:[scrollbar-width:none]`}>
        <h1 className="mb-2 px-1.5 text-xl font-semibold tracking-tight phone:sr-only">{w.area}</h1>
        {setup?.page && BOOKING_TABS.map((name) => (
          <button key={name} type="button" aria-current={tab === name ? "page" : undefined} onClick={() => onRoute({ tab: name })} className="flex h-8.5 items-center gap-2.5 rounded-[7px] px-2 phone:h-10 phone:shrink-0 phone:px-3 text-left hover:bg-hover aria-[current=page]:bg-hover aria-[current=page]:font-semibold">
            <Icon name={ICONS[name]} /><span className="flex-1">{w.tabs[name]}</span>
            {name === "list" && state.requests > 0 && <span aria-label={w.waitingCount(state.requests)} className="grid h-4.5 min-w-4.5 place-items-center rounded-full bg-ink px-1 text-[11px] font-semibold text-paper">{state.requests}</span>}
          </button>
        ))}
      </nav>
      <main className="@container min-w-0 flex-1 overflow-y-auto px-10 py-4 phone:min-h-0 phone:px-4">
        <div>
          {setup?.page && !item && (!online || tab === "list" || tab === "page") && <h2 className="mb-2 text-xl font-semibold tracking-tight">{w.tabs[tab]}</h2>}
          {!online && state.status !== "loading" && <p role="status" className="mb-3 text-mute">{w.offline}</p>}
          {online && failed && <div role="status" className="mb-3 text-mute">{w.failed} <button type="button" onClick={() => setAgain(again + 1)} className="button ml-1.5 bg-side">{w.retry}</button></div>}
          {!setup && (online ? !failed : state.status === "loading") && <p className="text-mute">{w.loading}</p>}
          {part && !editing && (
            // The bookings themselves can still be read.
            <fieldset disabled={!online} hidden={!online && !(part.setup.page && tab === "list")} className="contents">
              {!part.setup.page ? <Start {...part} name={name} onStarted={() => onRoute({ tab: "offers", item: part.setup.offers.length ? undefined : "new" })} /> : tab === "offers" ? <Offers {...part} /> : tab === "hours" ? <Schedules {...part} /> : tab === "page" ? <PageForm {...part} page={part.setup.page} /> : <List {...part} />}
            </fieldset>
          )}
        </div>
      </main>
      </>}
    </>
  )
}

export const siteOf = ({ site }: Setup) => site || location.origin

function Start({ setup, state, run, name: known, onStarted }: Part & { name?: string; onStarted: () => void }) {
  const [name, setName] = useState(known ?? "")
  const [typed, setHandle] = useState<string>()
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const handle = typed ?? slugOf(name)
  async function create() {
    if (!name.trim() || !isSlug(handle) || handle.length < 3) return setError(name.trim() ? w.handleWrong : w.nameMissing)
    setBusy(true)
    const failure = await run({ action: "savePage", page: { handle, name: name.trim(), ignored: [], notify: true, lang: locale }, tz: viewTz(), hours: w.workHours })
    setBusy(false)
    if (failure) setError(failure === "stale" ? w.handleTaken : w.failed)
    else onStarted()
  }
  return (
    <form
      noValidate className="max-w-105 pt-6"
      onSubmit={(event) => {
        event.preventDefault()
        void create()
      }}
    >
      <h2 className="text-xl font-semibold tracking-tight">{w.start}</h2>
      <p className="mt-1.5 mb-5 leading-relaxed text-mute">{w.startText}</p>
      <label className="mb-3 block"><span className="mb-1 block font-medium">{w.pageName}</span><input value={name} maxLength={100} onChange={(event) => setName(event.target.value)} className="field" /></label>
      <label className="block"><span className="mb-1 block font-medium">{w.handle}</span><AddressInput label={w.handle} prefix={`${siteOf(setup)}/b/`} value={handle} onChange={setHandle} /></label>
      <p className="mt-1 text-mute">{w.handleText}</p>
      {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      <button type="submit" disabled={busy || state.status !== "ready"} className="button primary mt-5">{w.startButton}</button>
    </form>
  )
}

export function AddressInput({ label, prefix, value, onChange }: { label: string; prefix: string; value: string; onChange: (value: string) => void }) {
  return (
    <span className="flex h-7.5 phone:h-10 items-center rounded-[7px] bg-side pl-2 focus-within:bg-paper focus-within:outline-2 focus-within:outline-ink hover:bg-hover">
      <span className="max-w-60 phone:max-w-[55%] truncate text-mute">{prefix.replace(/^https?:\/\//, "")}</span>
      <input aria-label={label} value={value} maxLength={60} autoCapitalize="none" spellCheck={false} onChange={(event) => onChange(event.target.value.toLowerCase().replace(/\s/g, "-"))} className="h-full min-w-0 flex-1 bg-transparent pr-2 outline-0" />
    </span>
  )
}

function List({ setup, run, onMessage }: Part) {
  const [asking, setAsking] = useState<{ booking: Booking; action: "decline" | "cancel" }>()
  const [reason, setReason] = useState("")
  const [busy, setBusy] = useState(false)
  const now = new Date().toISOString()
  const ahead = (booking: Booking) => Date.parse(booking.end) > Date.parse(now)
  const requests = setup.bookings.filter((one) => one.status === "pending" && ahead(one))
  const upcoming = setup.bookings.filter((one) => one.status === "accepted" && ahead(one))
  const past = setup.bookings.filter((one) => !requests.includes(one) && !upcoming.includes(one)).reverse()
  const act = async (command: BookingCommand) => {
    setBusy(true)
    const failure = await run(command)
    setBusy(false)
    if (failure) onMessage(failure === "stale" ? w.outdated : failure === "refused" ? w.lockedEvent : w.failed)
  }
  const ask = (booking: Booking, action: "decline" | "cancel") => {
    setReason("")
    setAsking({ booking, action })
  }
  const group = (title: string, bookings: Booking[]) =>
    bookings.length > 0 && (
      <section aria-label={title} className="mb-7">
        <h3 className="mb-1 font-semibold">{title}</h3>
        <ul>
          {bookings.map((one) => {
            const [start, end] = [inTz(one.start, viewTz()), inTz(one.end, viewTz())]
            return (
              <li key={one.id} className="flex items-start gap-4 border-t border-line py-3 @5xl:gap-8 phone:flex-col phone:gap-2">
                <div className="w-44 shrink-0"><div className="font-medium">{longDay(start)}</div><div className="text-mute">{formatTime(start)}–{formatTime(end)}</div></div>
                <div className="min-w-0 flex-1 select-text @5xl:grid @5xl:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] @5xl:gap-x-8 phone:w-full">
                  <div>
                  <div className="truncate font-medium">{one.title}</div>
                  <div className="wrap-anywhere">{one.visitor.name} <span className="text-mute">{one.visitor.email}</span></div>
                  {one.place && <p className="mt-1 flex items-start gap-1.5 wrap-anywhere"><span className="mt-0.5 text-mute"><Sign name={signOfPlace(one.place)} /></span><span className="min-w-0">{one.place}{one.placeByGuest && <span className="text-mute"> ({w.placeByGuest})</span>}</span></p>}
                  </div>
                  <div className="max-w-160">
                  {one.answers.length > 0 && <dl className="mt-1.5 flex flex-col gap-1">{one.answers.map(({ question, answer }, i) => <div key={i} className={answer === AGREED ? "flex flex-row-reverse justify-end gap-1.5" : ""}><dt className="text-mute wrap-anywhere">{question}</dt><dd className="whitespace-pre-wrap wrap-anywhere">{answer}</dd></div>)}</dl>}
                  {one.visitor.notes && <p className="mt-1 whitespace-pre-wrap wrap-anywhere text-mute">{one.visitor.notes}</p>}
                  {(one.status === "declined" || one.status === "cancelled") && <p className="mt-1 wrap-anywhere text-mute">{[w.status[one.status], one.reason].filter(Boolean).join(": ")}</p>}
                  {one.status === "accepted" && (one.answer === "accepted" || one.answer === "tentative") && <p className="mt-1 text-mute">{w.answers[one.answer]}</p>}
                  {one.said && <p className="mt-1 whitespace-pre-wrap wrap-anywhere"><span className="text-mute">{w.wrote}: </span>{one.said}</p>}
                  {one.undelivered && <p className="mt-1 text-danger">{w.undelivered}</p>}
                  </div>
                </div>
                {one.status === "pending" && ahead(one) && (
                  <div className="flex shrink-0 justify-end gap-1.5 @5xl:w-48">
                    <button type="button" onClick={() => ask(one, "decline")} className="button bg-side">{w.decline}</button>
                    <button type="button" disabled={busy} onClick={() => void act({ action: "accept", id: one.id })} className="button primary">{w.accept}</button>
                  </div>
                )}
                {one.status === "accepted" && ahead(one) && <div className="flex shrink-0 justify-end @5xl:w-48"><button type="button" onClick={() => ask(one, "cancel")} className="button bg-side">{w.cancelBooking}</button></div>}
                {!ahead(one) && <span className="w-48 shrink-0 not-@5xl:hidden" />}
              </li>
            )
          })}
        </ul>
      </section>
    )
  return (
    <>
      {setup.bookings.length === 0 && <p className="text-mute">{w.nothing}</p>}
      {group(w.requests, requests)}
      {group(w.upcoming, upcoming)}
      {group(w.past, past)}
      <AlertDialog open={asking !== undefined} onOpenChange={(open) => !open && setAsking(undefined)}>
        <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
        <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-96 max-w-[calc(100vw-2rem)] p-5">
          <AlertDialogTitle className="text-[15px] font-semibold">{asking?.action === "cancel" ? w.cancelTitle : w.declineTitle}</AlertDialogTitle>
          <AlertDialogDescription className="mt-1 mb-3 wrap-anywhere text-mute">{asking && (setup.mail && !asking.booking.undelivered ? w.tellByMail : w.tellText)(asking.booking.visitor.email)}</AlertDialogDescription>
          <label className="block"><span className="mb-1 block">{w.reason}</span><textarea value={reason} rows={3} maxLength={1000} onChange={(event) => setReason(event.target.value)} className="field h-auto resize-none py-1.5" /></label>
          <div className="mt-4 flex justify-end gap-1.5">
            <AlertDialogClose className="button">{w.back}</AlertDialogClose>
            <button
              type="button" className="button primary"
              onClick={() => {
                if (asking) void act({ action: asking.action, id: asking.booking.id, reason })
                setAsking(undefined)
              }}
            >
              {asking?.action === "cancel" ? w.cancelBooking : w.decline}
            </button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
