import { useState } from "react"
import type { Calendar } from "../api"
import { type Call, firstHome, CALLS } from "../calls"
import { now } from "../dates"
import { Choice, Swatch } from "../parts/Choice"
import { DateField } from "../parts/DateField"
import { Sign } from "../parts/brands"
import { Icon } from "../parts/icons"
import { PLACE_SIGNS } from "./places"
import { Row } from "../parts/Preferences"
import { Toggle } from "../parts/Toggle"
import { describeMinutes } from "../reminders"
import type { Ask, Offer, Place, PlaceKind, Schedule } from "./api"
import { AddressInput, type Part, siteOf } from "./Bookings"
import { hasOwnText, hasPostcode, scheduleOf } from "./draft"
import { slugOf } from "./hours"
import { Amount, Field } from "./Offers"
import { Questions } from "./Questions"
import { dayName, hoursText, week } from "./Schedules"
import { w } from "./words"

export type SectionProps = Part & { draft: Offer; /** It is saved already, so its link may be out there. */ known: boolean; calendars: Calendar[]; makes: (call: Call, calendar?: Calendar) => boolean; set: (change: Partial<Offer>) => void }

const today = () => now().slice(0, 10)
const BUFFERS = [0, 5, 10, 15, 30, 45, 60, 90, 120]
const NOTICES = [0, 60, 120, 240, 720, 1440, 2880, 10080]
/** Minutes before the start. */
const REMINDERS = [10080, 2880, 1440, 120, 60]
const STEPS = [5, 10, 15, 20, 30, 45, 60, 90, 120]
export const MOST = [1, 2, 3, 4, 5, 6, 8, 10, 15, 20]
const LENGTHS = [15, 30, 45, 60, 90]
const PLACES: PlaceKind[] = ["address", "meet", "teams", "online", "phone", "guest"]
const ASKS: Ask[] = ["no", "optional", "required"]
const chip = "button bg-side px-2.5 aria-pressed:bg-ink aria-pressed:text-paper"
export const Narrow = ({ children }: { children: React.ReactNode }) => <span className="w-48 phone:w-full">{children}</span>

export function SetUp({ draft, known, calendars, makes, set, setup }: SectionProps) {
  const team = setup.team
  /** With a team it is enough when one of them can. Who cannot is shown next to them. */
  const able = (call: Call) => (team ? team.people.some(({ calls }) => calls.includes(call)) : calendars.some((one) => makes(call, one)))
  // The link follows the title until someone types one.
  const [ownSlug, setOwnSlug] = useState(known || draft.slug !== slugOf(draft.title))
  const place = (id: string, change: Partial<Place>) => set({ places: draft.places.map((one) => (one.id === id ? { ...one, ...change } : one)) })
  /** A call needs a calendar of its service, so that one comes along. */
  const pick = (id: string, kind: PlaceKind) => {
    const call = CALLS.find((one) => one === kind)
    const other = !team && call && !makes(call, calendars.find((one) => one.id === draft.calendarId)) ? firstHome(calendars.filter((one) => makes(call, one))) : undefined
    set({ places: draft.places.map((one) => (one.id === id ? { ...one, kind } : one)), ...(other && { calendarId: other.id }) })
  }
  const kinds = PLACES.filter((kind) => CALLS.every((call) => call !== kind || able(call) || draft.places.some((one) => one.kind === kind)))
  const target = calendars.some(({ id }) => id === draft.calendarId)
  return (
    <>
      <Field label={w.title}><input value={draft.title} maxLength={200} onChange={(event) => set({ title: event.target.value, ...(!ownSlug && { slug: slugOf(event.target.value) }) })} className="field" /></Field>
      <Field label={w.slug}>
        <AddressInput
          label={w.slug} prefix={`${siteOf(setup)}/b/${setup.page!.handle}/`} value={draft.slug}
          onChange={(slug) => {
            setOwnSlug(true)
            set({ slug })
          }}
        />
      </Field>
      <Field label={w.description}><textarea value={draft.description} rows={4} maxLength={2000} onChange={(event) => set({ description: event.target.value })} className="field h-auto resize-none py-1.5" /></Field>
      <Lengths draft={draft} set={set} />
      <section aria-label={w.places} className="border-t border-line py-4">
        <h4 className="font-medium">{w.places}</h4>
        <p className="mb-2.5 text-mute">{w.placesText}</p>
        <ul className="flex flex-col gap-2">
          {draft.places.map((one, i) => (
            <li key={one.id} className="flex items-center gap-1.5 phone:flex-wrap">
              <span className="w-38 shrink-0 phone:flex-1"><Choice label={w.placeKind(i + 1)} value={one.kind} items={kinds.map((kind) => ({ value: kind, label: w.placeKinds[kind], mark: <Sign name={PLACE_SIGNS[kind]} /> }))} onChange={(kind) => pick(one.id, kind as PlaceKind)} /></span>
              <span className="min-w-0 flex-1 phone:order-last phone:basis-full">
                {hasOwnText(one) ? <input aria-label={w.placeInput(i + 1)} value={one.text} maxLength={500} placeholder={w.placeInputs[one.kind]} onChange={(event) => place(one.id, { text: event.target.value })} className="field" /> : <span className="px-2 text-mute">{w.placeInputs[one.kind]}</span>}
              </span>
              <button type="button" aria-label={w.removePlace(i + 1)} title={w.removePlace(i + 1)} onClick={() => set({ places: draft.places.filter(({ id }) => id !== one.id) })} className="icon-button"><Icon name="close" /></button>
            </li>
          ))}
        </ul>
        {draft.places.length < 10 && <button type="button" onClick={() => set({ places: [...draft.places, { id: crypto.randomUUID(), kind: "address", text: "" }] })} className="button mt-2 bg-side"><Icon name="plus" />{w.addPlace}</button>}
      </section>
      {!team && <Row title={w.calendar}>
        <Narrow>
          <Choice
            label={w.calendar} value={target ? draft.calendarId! : ""}
            items={[...(target ? [] : [{ value: "", label: w.noCalendar }]), ...calendars.map(({ id, name, color }) => ({ value: id, label: name, mark: <Swatch color={color} /> }))]}
            onChange={(calendarId) => set({ calendarId })}
          />
        </Narrow>
      </Row>}
    </>
  )
}

function Lengths({ draft: { minutes, lengths }, set }: Pick<SectionProps, "draft" | "set">) {
  const [other, setOther] = useState(120)
  const several = lengths.length > 0
  const offer = (next: number[]) => {
    const sorted = [...new Set(next)].sort((a, b) => a - b)
    if (sorted.length && sorted.length <= 12) set({ lengths: sorted, minutes: sorted.includes(minutes) ? minutes : sorted[0] })
  }
  return (
    <section aria-label={w.length} className="border-t border-line py-4">
      <h4 className="mb-2.5 font-medium">{w.length}</h4>
      {!several ? (
        <div className="flex flex-wrap items-center gap-1.5">
          {LENGTHS.map((n) => <button key={n} type="button" aria-label={w.minutes(n)} aria-pressed={minutes === n} onClick={() => set({ minutes: n })} className={chip}>{n}</button>)}
          <Amount label={w.length} min={5} max={1440} step={5} value={minutes} onChange={(minutes) => set({ minutes })} />
        </div>
      ) : (
        <>
          <div role="group" aria-label={w.offeredLengths} className="flex flex-wrap items-center gap-1.5">
            {[...new Set([...LENGTHS, ...lengths])].sort((a, b) => a - b).map((n) => <button key={n} type="button" aria-label={w.minutes(n)} aria-pressed={lengths.includes(n)} onClick={() => offer(lengths.includes(n) ? lengths.filter((one) => one !== n) : [...lengths, n])} className={chip}>{n}</button>)}
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <Amount label={w.otherLength} min={5} max={1440} step={5} value={other} onChange={setOther} />
            <button type="button" disabled={lengths.includes(other) || lengths.length >= 12} onClick={() => offer([...lengths, other])} className="button bg-side">{w.add}</button>
            {lengths.length >= 12 && <span className="text-mute">{w.tooManyLengths}</span>}
          </div>
        </>
      )}
      <div className="mt-2">
        <Row title={w.severalLengths} text={w.severalLengthsText}><Toggle label={w.severalLengths} checked={several} onChange={(on) => (on ? offer([minutes, minutes === 60 ? 30 : 60]) : set({ lengths: [] }))} /></Row>
        {several && <Row title={w.usualLength}><Narrow><Choice label={w.usualLength} value={String(minutes)} items={lengths.map((n) => ({ value: String(n), label: w.minutes(n) }))} onChange={(next) => set({ minutes: Number(next) })} /></Narrow></Row>}
      </div>
    </section>
  )
}

export function Times({ draft, set, setup, onGo }: SectionProps) {
  const schedule = setup.schedules.find(({ id }) => id === draft.scheduleId)
  const exceptions = Object.keys(schedule?.days ?? {}).length
  return (
    <>
      <Field label={w.schedule}><Choice label={w.schedule} value={draft.scheduleId} items={setup.schedules.map(({ id, name }) => ({ value: id, label: name }))} onChange={(scheduleId) => set({ scheduleId })} /></Field>
      {schedule && (
        <>
          <dl className="rounded-xl border border-line px-4 py-1.5">
            {week.map((day) => <div key={day} className="flex gap-4 py-1.5"><dt className="w-28 shrink-0">{dayName(day)}</dt><dd className={schedule.weekly[day].length ? "" : "text-mute"}>{hoursText(schedule.weekly[day])}</dd></div>)}
          </dl>
          {exceptions > 0 && <p className="mt-2 text-mute">{w.exceptionCount(exceptions)}</p>}
          <button type="button" onClick={() => onGo({ tab: "hours", item: schedule.id })} className="button mt-3 bg-side">{w.editSchedule}</button>
        </>
      )}
    </>
  )
}

/** The server takes no more. */
const COMPANIONS = 10

export function Form({ draft, set, setup }: SectionProps) {
  return (
    <>
      <section aria-label={w.alwaysAsked}>
        {[w.yourName, w.yourEmail].map((name) => <Row key={name} title={name}><span className="text-mute">{w.required}</span></Row>)}
        <Row title={w.messageField}><Narrow><Choice label={w.messageField} value={draft.notes} items={ASKS.map((ask) => ({ value: ask, label: w.asks[ask] }))} onChange={(notes) => set({ notes: notes as Ask })} /></Narrow></Row>
        <Row title={w.companions} text={setup.mail ? w.companionsText : undefined}>
          <Narrow><Choice label={w.companions} value={String(draft.companions ?? 0)} items={[{ value: "0", label: w.asks.no }, ...Array.from({ length: COMPANIONS }, (_, i) => ({ value: String(i + 1), label: w.upTo(i + 1) }))]} onChange={(next) => set({ companions: Number(next) || undefined })} /></Narrow>
        </Row>
      </section>
      <Questions questions={draft.questions} onChange={(questions) => set({ questions })} />
    </>
  )
}

export function After({ draft, set, setup }: SectionProps) {
  return (
    <>
      <Row title={w.confirm} text={w.confirmText}><Toggle label={w.confirm} checked={draft.confirm} onChange={(confirm) => set({ confirm })} /></Row>
      <div className="border-t border-line pt-4">
        <Field label={w.eventTitle} text={w.eventTitleText}><input value={draft.eventTitle} maxLength={200} placeholder="{offer}: {name}" onChange={(event) => set({ eventTitle: event.target.value })} className="field" /></Field>
        <div className="-mt-1 mb-4 flex flex-wrap gap-1.5">
          {([["{offer}", w.insertOffer], ["{name}", w.insertName]] as const).map(([mark, label]) => <button key={mark} type="button" disabled={draft.eventTitle.includes(mark)} onClick={() => set({ eventTitle: `${draft.eventTitle.trimEnd()} ${mark}`.trim() })} className="button bg-side"><Icon name="plus" />{label}</button>)}
        </div>
        <Field label={w.thanks}><textarea value={draft.thanks} rows={4} maxLength={2000} placeholder={w.thanksHint} onChange={(event) => set({ thanks: event.target.value })} className="field h-auto resize-none py-1.5" /></Field>
        <Field label={w.redirect} text={w.redirectText}><input type="url" value={draft.redirect} maxLength={1000} placeholder="https://" autoCapitalize="none" spellCheck={false} onChange={(event) => set({ redirect: event.target.value })} className="field" /></Field>
      </div>
      {setup.mail && <Reminders draft={draft} set={set} />}
    </>
  )
}

function Reminders({ draft, set }: Pick<SectionProps, "draft" | "set">) {
  const reminders = [...(draft.reminders ?? [])].sort((a, b) => b - a)
  const known = [...new Set([...REMINDERS, ...reminders])].sort((a, b) => b - a)
  const full = reminders.length >= 5
  /** Nothing instead of an empty list, as the server has it. */
  const save = (next: number[]) => set({ reminders: next.length ? next : undefined })
  return (
    <section aria-label={w.reminders} className="border-t border-line pt-4">
      <h3 className="font-medium">{w.reminders}</h3>
      <p className="mt-1 mb-2 text-mute">{w.remindersText}</p>
      <div className="mb-4 flex flex-wrap gap-1.5">
        {known.map((minutes) => {
          const on = reminders.includes(minutes)
          return <button key={minutes} type="button" aria-pressed={on} disabled={!on && full} onClick={() => save(on ? reminders.filter((other) => other !== minutes) : [...reminders, minutes])} className={chip}>{describeMinutes(minutes, false)}</button>
        })}
      </div>
      {reminders.length > 0 && <Field label={w.reminderText}><textarea value={draft.reminderText ?? ""} rows={3} maxLength={500} placeholder={w.reminderTextHint} onChange={(event) => set({ reminderText: event.target.value || undefined })} className="field h-auto resize-none py-1.5" /></Field>}
    </section>
  )
}

/** The longest way there. */
const WAYS = [30, 60, 90, 120, 180, 240]

/** Belongs to the availability, so it is saved apart from the booking type. */
function Home({ schedule, run, onMessage }: { schedule: Schedule } & Pick<SectionProps, "run" | "onMessage">) {
  const [home, setHome] = useState(schedule.home)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  async function save() {
    if (busy) return
    if (!hasPostcode(home)) return setError(w.homeNeeded)
    setBusy(true)
    const failure = await run({ action: "saveSchedule", schedule: { ...schedule, home: home.trim() } })
    setBusy(false)
    if (failure) return setError(failure === "invalid" ? w.homeWrong : w.failed)
    onMessage(w.saved)
  }
  return (
    <div className="border-b border-line py-3">
      <label className="block">
        <span className="mb-1 block font-medium">{w.home}</span>
        <input
          value={home} maxLength={500} autoComplete="street-address" placeholder={w.homeHint} aria-invalid={error !== undefined} className="field"
          onChange={(event) => setHome(event.target.value)}
          onKeyDown={(event) => {
            // Otherwise the whole booking type would be saved.
            if (event.key !== "Enter") return
            event.preventDefault()
            void save()
          }}
        />
      </label>
      {error && <p role="alert" className="mt-1.5 text-danger">{error}</p>}
      <div className="mt-1.5 flex items-center gap-3"><p className="flex-1 text-mute">{w.homeShared(schedule.name)}</p>{home.trim() !== schedule.home && <button type="button" disabled={busy} onClick={() => void save()} className="button shrink-0 bg-side">{w.saveHome}</button>}</div>
    </div>
  )
}

export const numbers = (values: number[], value: number, name: (n: number) => string) => [...new Set([...values, value])].sort((a, b) => a - b).map((n) => ({ value: String(n), label: name(n) }))

export function Limits({ draft, set, setup, run, onMessage }: SectionProps) {
  const pick = (name: "before" | "after" | "notice" | "step", label: string, values: number[], text?: string) => (
    <Row title={label} text={text}><Narrow><Choice label={label} value={String(draft[name])} items={numbers(values, draft[name], (n) => (n ? w.minutes(n) : w.none))} onChange={(next) => set({ [name]: Number(next) })} /></Narrow></Row>
  )
  const most = (name: "perDay" | "perWeek" | "perGuest", label: string, text?: string) => (
    <Row title={label} text={text}><Narrow><Choice label={label} value={String(draft[name] ?? "none")} items={[{ value: "none", label: w.noLimit }, ...numbers(MOST, draft[name] ?? 1, String)]} onChange={(next) => set({ [name]: next === "none" ? null : Number(next) })} /></Narrow></Row>
  )
  const schedule = scheduleOf(draft, setup)
  const period = draft.firstDay !== null || draft.lastDay !== null
  return (
    <>
      {pick("before", w.before, BUFFERS)}
      {pick("after", w.after, BUFFERS)}
      <Row title={w.travel} text={w.travelText}><Toggle label={w.travel} checked={Boolean(draft.travel)} onChange={(on) => set({ travel: on ? { most: 90 } : undefined })} /></Row>
      {draft.travel && (
        <>
          <Row title={w.longestWay} text={w.longestWayText}><Narrow><Choice label={w.longestWay} value={String(draft.travel.most)} items={numbers(WAYS, draft.travel.most, (n) => w.minutes(n))} onChange={(next) => set({ travel: { most: Number(next) } })} /></Narrow></Row>
          {schedule && <Home key={schedule.id + schedule.home} schedule={schedule} run={run} onMessage={onMessage} />}
          {draft.who && !schedule && <p className="py-2 leading-relaxed text-mute">{w.team.travelText}</p>}
          {!draft.places.some(({ kind }) => kind === "address" || kind === "guest") && <p className="py-2 text-mute">{w.travelNowhere}</p>}
          <p className="pb-3 text-mute">{w.travelSource} <a href="https://www.geonames.org" target="_blank" rel="noopener noreferrer" className="underline">GeoNames</a> (CC BY 4.0).</p>
        </>
      )}
      {pick("notice", w.notice, NOTICES, w.noticeText)}
      {pick("step", w.step, STEPS)}
      <Row title={w.ahead}><Amount label={w.ahead} min={1} max={730} step={1} value={draft.ahead} onChange={(ahead) => set({ ahead })} /></Row>
      <Row title={w.onlyPeriod}><Toggle label={w.onlyPeriod} checked={period} onChange={(on) => set(on ? { firstDay: today(), lastDay: today() } : { firstDay: null, lastDay: null })} /></Row>
      {period && (
        <>
          <Row title={w.firstDay}><DateField label={w.firstDay} value={draft.firstDay ?? today()} onChange={(firstDay) => set({ firstDay })} /></Row>
          <Row title={w.lastDay}><DateField label={w.lastDay} value={draft.lastDay ?? today()} onChange={(lastDay) => set({ lastDay })} /></Row>
        </>
      )}
      {!draft.who && most("perDay", w.perDay)}
      {!draft.who && most("perWeek", w.perWeek)}
      {most("perGuest", w.perGuest, w.perGuestText)}
    </>
  )
}
