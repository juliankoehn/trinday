import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { Accordion, AccordionHeader, AccordionItem, AccordionPanel, AccordionTrigger } from "@ui-sdk/react/accordion"
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible"
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react"
import { ApiError, type Failure, type Included } from "../api"
import { viewTz } from "../dates"
import { plain, teamFile } from "../export"
import { format, formatTime, locale, t } from "../i18n"
import { Sign, signOfPlace } from "../parts/brands"
import { Billing } from "../parts/Billing"
import { Icon, type IconName } from "../parts/icons"
import { endDay, isSoon } from "../parts/PlanEnd"
import { useIncluded } from "../parts/PlanSettings"
import { type BookingRoute, BOOKING_TABS, type BookingTab, type OfferSection, TEAM_TABS } from "../route"
import type { ExportFile } from "../shell"
import type { State, Store } from "../store"
import type { Booking, BookingCommand, Setup } from "./api"
import { type AskTakers, HandOver, isOpen, partyOf } from "./HandOver"
import { isSlug, slugOf } from "./hours"
import { OfferEditor } from "./OfferEditor"
import { Embed } from "./Embed"
import { Look } from "./Look"
import { Offers } from "./Offers"
import { PageForm } from "./PageForm"
import { Schedules } from "./Schedules"
import { Spaces, Whose } from "./Spaces"
import { NewTeam, People, TeamPage } from "./TeamPages"
import { setupOf, sharedOf, type Team, type TeamBookingCommand, teamCommand, type TeamSetup } from "./team"
import { inTz, reveal, shortDay, w } from "./words"

/** What an agreement is answered with. */
const AGREED = "✓"
type Where = { team?: string; tab: BookingTab; item?: string; section?: OfferSection }
/** Resolves to what went wrong. */
export type Run = (command: BookingCommand) => Promise<Failure | undefined>
export type Part = { setup: Setup; state: State; /** The calendar new events go to. */ home?: string; run: Run; item?: string; onItem: (id?: string, /** Nothing is left to save there. */ done?: boolean) => void; /** Another page of the same area. */ onGo: (to: Where, done?: boolean) => void; preview: Store["preview"]; /** Those guests cannot book without a plan. */ paused?: string[]; /** Lets this one go on instead. */ keep: (offer: string) => Promise<void>; onPlan: () => void; /** Who of the team could take over bookings. */ takers: AskTakers; onMessage: (text: string) => void; confirm: (title: string, text: string, label?: string) => Promise<boolean> }

type Props = { state: State; home?: string; store: Store; route: BookingRoute; /** Suggested for the page. */ name?: string; /** Leads to the plan of the user. */ onPlan: () => void; onRoute: (to: Where, /** Nothing is left to save there. */ done?: boolean) => void; /** Saves to the downloads of the user, and says how it went. */ onSave?: (folder: string, files: ExportFile[]) => Promise<void> } & Pick<Part, "onMessage" | "confirm">

const ICONS: Record<BookingTab, IconName> = { offers: "link", list: "calendar", hours: "clock", page: "zone", look: "edit", embed: "code", people: "people", plan: "check" }

export function Bookings({ state, home, store, route, name, onPlan, onRoute, onSave, onMessage, confirm }: Props) {
  const [own, setOwn] = useState<Setup>()
  const [teams, setTeams] = useState<Team[]>()
  const [shared, setShared] = useState<TeamSetup>()
  const { team } = route
  const onScreen = useRef(team)
  useEffect(() => void (onScreen.current = team), [team])
  /** What is on screen: the one of the team, or the user's own. */
  const setup = useMemo(() => (!team ? own : shared?.team.id === team ? setupOf(shared) : undefined), [own, shared, team])
  const [failed, setFailed] = useState(false)
  const [again, setAgain] = useState(0)
  const online = state.status === "ready"
  const { tab } = route
  // The events change with every booking, also with those someone else just made.
  useEffect(() => {
    let current = true
    if (online) {
      void Promise.all([store.booking(), team && team !== "new" ? store.teamBooking(team) : undefined]).then(
        ([next, of]) => {
          if (!current) return
          setOwn(next)
          setFailed(false)
          if (of) setShared(of)
          if (next.teams) store.teams().then((all) => current && setTeams(all), () => {})
        },
        (error) => {
          if (!current) return
          if (!team || !(error instanceof ApiError) || error.kind !== "notFound") return setFailed(true)
          onMessage(w.team.gone)
          onRoute({ tab: "offers" }, true)
        },
      )
    }
    return () => void (current = false)
  }, [store, online, state.events, state.requests, again, team])
  // The others of a team change it too, and nothing here tells us.
  useEffect(() => {
    if (!team) return
    const look = () => setAgain((again) => again + 1)
    addEventListener("focus", look)
    return () => removeEventListener("focus", look)
  }, [team])

  const attempt = useCallback(
    async (work: () => Promise<unknown>) => {
      try {
        await work()
        setFailed(false)
      } catch (error) {
        // Someone else changed it, so what is shown here is old.
        if (error instanceof ApiError && (error.kind === "refused" || error.kind === "stale")) setAgain((again) => again + 1)
        return error instanceof ApiError ? error.kind : "unavailable"
      }
    },
    [],
  )
  const command = (command: TeamBookingCommand) =>
    attempt(async () => {
      const next = await store.teamBooking(team!, command)
      // Another team may be on screen by now, with something typed in.
      if (onScreen.current === team) setShared(next)
    })
  const run: Run = (next) => (shared && team ? command(teamCommand(next, shared)) : attempt(async () => setOwn(await store.booking(next))))
  const preview = useCallback<Store["preview"]>((offer, range) => (team ? store.teamPreview(team, sharedOf(offer), range) : store.preview(offer, range)), [store, team])
  const takers = useCallback<AskTakers>((of) => store.takers(team!, of), [store, team])
  const go: Part["onGo"] = (to, done) => onRoute({ ...(team && { team }), ...to }, done)
  const manage: Parameters<typeof TeamPage>[0]["manage"] = async (next) => {
    const look = () => setAgain((again) => again + 1)
    try {
      const view = await store.team(team!, next)
      // Whoever left would only learn that the team is gone.
      if (next.action !== "leave") look()
      return view
    } catch (error) {
      look()
      throw error
    }
  }
  const [chosen, setChosen] = useState<Included>()
  const included = useIncluded(store, online, own?.offers, chosen)
  const keep = async (id: string) => setChosen(await store.choosePlan({ action: "keepOffer", id }))
  const fixed = setup?.team?.team.role === "member"
  /** The one just founded or joined may not be among them yet. */
  const known = shared && team === shared.team.id && !teams?.some(({ id }) => id === team) ? [...(teams ?? []), shared.team] : teams
  const tabs: readonly BookingTab[] = team ? (!setup ? [] : TEAM_TABS.filter((name) => (setup.page || name === "people" || name === "page" || name === "plan") && !(fixed && (name === "hours" || name === "page" || name === "look" || name === "embed" || name === "plan")) && (name !== "plan" || included))) : setup?.page ? BOOKING_TABS : own?.teams ? ["offers", "hours"] : []
  // One that is gone, or from an old link, shows the list.
  const found = setup && [{ id: "new" }, ...(tab === "offers" ? setup.offers : setup.schedules)].find(({ id }) => id === route.item)?.id
  // An open editor stays when its booking type is deleted elsewhere, and when a new one gets its address.
  const editor = useRef<{ item: string; key: number }>(undefined)
  const count = useRef(0)
  const place = `${team ?? ""}/${found}`
  if (tab !== "offers" || !route.item) editor.current = undefined
  else if (found && editor.current?.item !== place) editor.current = { item: place, key: ++count.current }
  const item = found ?? (route.item && `${team ?? ""}/${route.item}` === editor.current?.item ? route.item : undefined)
  const part: Part | undefined = setup && { setup, state, home, run, item, onItem: (id, done) => go({ tab, item: id }, done), onGo: go, preview, paused: team ? undefined : included?.paused.offers, keep, onPlan, takers, onMessage, confirm }
  const editing = part?.setup.page && !fixed && tab === "offers" && item
  return (
    <>
      {/* Hidden instead of gone, so that what was typed is still there once the server is back. */}
      {editing && <div hidden={!online} className="contents"><OfferEditor key={editor.current?.key} {...part} onCreated={(id) => void (editor.current = { item: `${team ?? ""}/${id}`, key: count.current })} section={route.section ?? "setup"} /></div>}
      {!(editing && online) && <>
      <nav aria-label={w.area} className={`${setup?.page || own?.teams || team ? "" : "phone:hidden"} flex w-59 shrink-0 flex-col gap-0.5 border-r border-line bg-side px-3.5 py-3 phone:w-auto phone:gap-1.5 phone:border-r-0 phone:border-b phone:px-2 phone:py-2`}>
        <h1 className="mb-2 px-1.5 text-xl font-semibold tracking-tight phone:sr-only">{w.area}</h1>
        {(own?.teams || team) && <Spaces active={team} teams={known} onPick={(next) => onRoute({ ...(next && { team: next }), tab: "offers" })} />}
        <div className="flex flex-col gap-0.5 phone:flex-row phone:gap-1 phone:overflow-x-auto phone:empty:hidden phone:[scrollbar-width:none]">
        {tabs.map((name) => (
          <button key={name} ref={tab === name ? reveal : undefined} type="button" aria-current={tab === name ? "page" : undefined} onClick={() => go({ tab: name })} className="flex h-8.5 items-center gap-2.5 rounded-[7px] px-2 phone:h-10 phone:shrink-0 phone:px-3 text-left hover:bg-hover aria-[current=page]:bg-hover aria-[current=page]:font-semibold">
            <Icon name={ICONS[name]} /><span className="flex-1">{w.tabs[name]}</span>
            {!team && name === "list" && state.requests > 0 && <span aria-label={w.waitingCount(state.requests)} className="grid h-4.5 min-w-4.5 place-items-center rounded-full bg-ink px-1 text-[11px] font-semibold text-paper">{state.requests}</span>}
          </button>
        ))}
        </div>
      </nav>
      <main className="@container min-w-0 flex-1 overflow-y-auto px-10 py-4 phone:min-h-0 phone:px-4">
        <div>
          {setup && (team || !!teams?.length) && <Whose team={setup.team} onInvite={fixed || tab === "people" ? undefined : () => go({ tab: "people" })} />}
          {setup?.page && !item && (!online || tab === "list" || tab === "page" || tab === "look" || tab === "embed" || tab === "people" || tab === "plan") && <h2 className="mb-2 text-xl font-semibold tracking-tight">{w.tabs[tab]}</h2>}
          {!online && state.status !== "loading" && <p role="status" className="mb-3 text-mute">{w.offline}</p>}
          {online && failed && <div role="status" className="mb-3 text-mute">{w.failed} <button type="button" onClick={() => setAgain(again + 1)} className="button ml-1.5 bg-side">{w.retry}</button></div>}
          {online && shared && setup?.team && tab !== "plan" && <TeamPlan shared={shared} fixed={fixed} onPlan={() => go({ tab: "plan" })} />}
          {!setup && team !== "new" && (online ? !failed : state.status === "loading") && <p className="text-mute">{w.loading}</p>}
          {team === "new" && online && own?.teams && <NewTeam store={store} name={own.page?.name ?? name} onFounded={(id) => onRoute({ team: id, tab: "page" }, true)} />}
          {part && !editing && (
            // The bookings themselves can still be read.
            <fieldset disabled={!online} hidden={!online && !(part.setup.page && tab === "list")} className="contents">
              {tab === "look" && part.setup.page && !fixed ? <Look key={team} store={store} team={team} name={part.setup.page.name} onPlan={team ? () => go({ tab: "plan" }) : onPlan} onMessage={onMessage} /> : tab === "embed" && part.setup.page && !fixed ? <Embed key={team} setup={part.setup} onMessage={onMessage} /> : team ? <OfTeam {...part} tab={tab} fixed={fixed} plan={included && <Billing key={team} store={store} team={team} email={own?.email ?? undefined} onChange={() => {}} onMessage={onMessage} />} people={own && <People {...part} store={store} own={own} manage={manage} onSit={(seat) => command({ action: "sit", ...seat })} onHours={() => onRoute({ tab: "hours", item: "new" })} onLeft={() => {
                onMessage(w.team.left)
                onRoute({ tab: "offers" }, true)
              }} />} page={<TeamPage key={team} {...part} manage={manage} onExport={onSave && (async () => {
                const [view, setup, brand] = await Promise.all([store.team(team), store.teamBooking(team), store.brand(team)])
                await onSave(w.team.exportFolder(plain(view.name), inTz(new Date().toISOString(), viewTz()).slice(0, 10)), [teamFile(view, setup, new Date(), brand)])
              })} />} /> : tab === "hours" && own?.teams && !part.setup.page ? <Schedules {...part} /> : !part.setup.page ? <Start {...part} name={name} onStarted={() => onRoute({ tab: "offers", item: part.setup.offers.length ? undefined : "new" })} /> : tab === "offers" ? <Offers {...part} /> : tab === "hours" ? <Schedules {...part} /> : tab === "page" ? <PageForm {...part} page={part.setup.page} /> : <List {...part} />}
            </fieldset>
          )}
        </div>
      </main>
      </>}
    </>
  )
}

/** Nobody new can book with the team, or soon nobody will. */
function TeamPlan({ shared: { paused, until, offers }, fixed, onPlan }: { shared: TeamSetup; fixed: boolean; onPlan: () => void }) {
  if (!offers.some(({ offer }) => offer.active) || !(paused || isSoon(until))) return null
  return (
    <div role="status" className="mb-4 flex items-center gap-4 rounded-xl border border-line bg-side px-4 py-3 phone:flex-col phone:items-start phone:gap-3">
      <p className="min-w-0 flex-1 leading-relaxed">{paused ? w.team.paused : w.team.pausing(endDay(until!))} <span className="text-mute">{fixed ? w.team.pausedMember : w.team.pausedText}</span></p>
      {!fixed && <button type="button" onClick={onPlan} className="button border border-line bg-paper">{t.planEnd.look}</button>}
    </div>
  )
}

/** The pages of a team. Its members only look at what they do not decide. */
function OfTeam({ tab, fixed, people, page, plan, ...part }: Part & { tab: BookingTab; fixed: boolean; people: React.ReactNode; page: React.ReactNode; /** Only where there are plans. */ plan: React.ReactNode }) {
  if (tab === "people") return people
  if (tab === "plan" && !fixed) return plan && <div className="max-w-160">{plan}</div>
  if (!part.setup.page) return fixed ? <p className="text-mute">{w.team.noPage}</p> : page
  if (tab === "offers" || (fixed && tab !== "list")) return <Offers {...part} />
  return tab === "hours" ? <Schedules {...part} /> : tab === "page" ? page : <List {...part} />
}

export const siteOf = ({ site }: Setup) => site || location.origin

export function Start({ setup, state, run, name: known, onStarted }: Pick<Part, "setup" | "state" | "run"> & { name?: string; onStarted: () => void }) {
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

/** Something that is known of a booking. */
const Known = ({ name, children }: { name: string; children: ReactNode }) => (
  <div className="grid gap-x-4 @xl:grid-cols-[11rem_minmax(0,1fr)]"><dt className="text-mute wrap-anywhere">{name}</dt><dd className="min-w-0 whitespace-pre-wrap wrap-anywhere">{children}</dd></div>
)
/** Days are stored as 2026-12-24. */
const answerText = (answer: string) => (answer === AGREED ? w.yes : /^\d{4}-\d\d-\d\d$/.test(answer) && !Number.isNaN(Date.parse(answer)) ? format(answer, { day: "numeric", month: "long", year: "numeric" }) : answer)

function List({ setup, run, takers, onMessage }: Part) {
  const [handing, setHanding] = useState<Booking>()
  const canHand = (one: Booking) => setup.team?.team.role === "admin" && one.offerId !== null && isOpen(one)
  const hand = (one: Booking) => canHand(one) && <button type="button" onClick={() => setHanding(one)} className="button bg-side">{w.team.handOver}</button>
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
  const row = (one: Booking) => {
    const [start, end] = [inTz(one.start, viewTz()), inTz(one.end, viewTz())]
    const waits = one.status === "pending" && ahead(one) && !one.leadId
    const on = one.status === "accepted" && ahead(one) && !one.leadId
    const off = one.status === "declined" || one.status === "cancelled"
    const brought = one.visitor.companions ?? []
    const lost = one.undelivered ? w.undelivered : one.companions?.some(({ undelivered }) => undelivered) && w.companionLost
    /** What the mark in the row is about, for one that is over or off. */
    const ended = off && (one.passedTo ? w.team.passedTo(one.passedTo) : w.status[one.status])
    return (
      <AccordionItem key={one.id} value={one.id} render={<li />} className="border-t border-line">
        <div className="flex items-center gap-3 phone:flex-wrap phone:gap-y-0 phone:pb-1">
          <AccordionHeader render={<h4 />} className="min-w-0 flex-1 phone:basis-full">
            <AccordionTrigger className="group flex min-h-13 w-full items-center gap-4 rounded-[7px] px-2 py-2 text-left hover:bg-hover phone:gap-3">
              <span className="w-28 shrink-0 phone:w-24"><span className="block font-medium">{shortDay(start)}</span><span className="block text-mute">{formatTime(start)}–{formatTime(end)}</span></span>
              <span className={`min-w-0 flex-1 ${off ? "text-mute" : ""}`}>
                <span className="block font-medium wrap-anywhere">{one.visitor.name}{brought.length > 0 && <span className="font-normal text-mute"> {w.andMore(brought.length)}</span>}</span>
                <span className="block text-mute wrap-anywhere">{one.title}</span>
              </span>
              {one.host && <span className="max-w-48 truncate text-mute not-@3xl:hidden">{w.team.with(partyOf(one).map(({ host }) => host).join(", "))}</span>}
              {ended && <span className="max-w-48 truncate text-mute">{ended}</span>}
              {lost && <span role="img" aria-label={lost} title={lost} className="text-danger"><Icon name="mail" /></span>}
              <span className="text-mute transition-transform group-data-open:rotate-180 motion-reduce:transition-none"><Icon name="down" /></span>
            </AccordionTrigger>
          </AccordionHeader>
          {waits && (
            <div className="flex shrink-0 gap-1.5 phone:pl-2">
              <button type="button" onClick={() => ask(one, "decline")} className="button bg-side">{w.decline}</button>
              <button type="button" disabled={busy} onClick={() => void act({ action: "accept", id: one.id })} className="button primary">{w.accept}</button>
            </div>
          )}
        </div>
        <AccordionPanel>
          <div className="max-w-160 px-2 pt-2 pb-4 select-text @3xl:pl-34">
            <dl className="flex flex-col gap-2">
              <Known name={w.yourEmail}><a href={`mailto:${one.visitor.email}`} className="underline underline-offset-2">{one.visitor.email}</a>{one.undelivered && <span className="block text-danger">{w.undelivered}</span>}</Known>
              {one.host && <Known name={w.team.theTeam}>{partyOf(one).map(({ host }) => host).join(", ")}</Known>}
              {one.place && <Known name={w.place}><span className="flex items-start gap-1.5"><span className="mt-0.5 text-mute"><Sign name={signOfPlace(one.place)} /></span><span className="min-w-0">{one.place}{one.placeByGuest && <span className="text-mute"> ({w.placeByGuest})</span>}</span></span></Known>}
              {brought.length > 0 && (
                <Known name={w.companions}>
                  <ul>
                    {brought.map(({ name, email }) => {
                      const reached = one.companions?.find((other) => other.email === email)
                      return <li key={email}>{name} <span className="text-mute">{email}</span>{reached && (reached.undelivered ? <span className="text-danger"> · {w.reached.lost}</span> : one.status === "accepted" && <span className="text-mute"> · {w.reached[reached.answer ?? "open"]}</span>)}</li>
                    })}
                  </ul>
                </Known>
              )}
              {one.answers.map(({ question, answer }, i) => <Known key={i} name={question}>{answerText(answer)}</Known>)}
              {one.visitor.notes && <Known name={w.messageField}>{one.visitor.notes}</Known>}
              {off && one.reason && <Known name={w.why}>{one.reason}</Known>}
              {one.said && <Known name={w.wrote}>{one.said}</Known>}
            </dl>
            {one.leadId && isOpen(one) && <p className="mt-2 text-mute">{one.mates?.[0] ? w.team.ledBy(one.mates[0].host) : w.team.ledByOther}</p>}
            {one.status === "accepted" && (one.answer === "accepted" || one.answer === "tentative") && <p className="mt-2 text-mute">{w.answers[one.answer]}</p>}
            {(on || (waits && canHand(one))) && <div className="mt-3 flex flex-wrap gap-1.5">{hand(one)}{on && <button type="button" onClick={() => ask(one, "cancel")} className="button bg-side">{w.cancelBooking}</button>}</div>}
          </div>
        </AccordionPanel>
      </AccordionItem>
    )
  }
  const rows = (bookings: Booking[]) => <Accordion render={<ul />} className="border-b border-line">{bookings.map(row)}</Accordion>
  const group = (title: string, bookings: Booking[]) =>
    bookings.length > 0 && (
      <section aria-label={title} className="mb-7">
        <h3 className="mb-1.5 font-semibold">{title}</h3>
        {rows(bookings)}
      </section>
    )
  return (
    <>
      {setup.bookings.length === 0 && <p className="text-mute">{w.nothing}</p>}
      {group(w.requests, requests)}
      {group(w.upcoming, upcoming)}
      {past.length > 0 && (
        <Collapsible defaultOpen={!requests.length && !upcoming.length} render={<section aria-label={w.past} />}>
          <h3><CollapsibleTrigger className="group mb-1.5 flex items-center gap-1.5 rounded-[7px] font-semibold phone:min-h-10">{w.past} <span className="font-normal text-mute">{past.length}</span><span className="text-mute transition-transform group-data-open:rotate-180 motion-reduce:transition-none"><Icon name="down" /></span></CollapsibleTrigger></h3>
          <CollapsiblePanel>{rows(past)}</CollapsiblePanel>
        </Collapsible>
      )}
      {handing && <HandOver booking={handing} ask={takers} onHand={(id, to) => run({ action: "handOver", id, to })} onClose={() => setHanding(undefined)} />}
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
