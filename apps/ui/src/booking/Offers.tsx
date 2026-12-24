import { NumberInput, NumberInputControl, NumberInputDecrement, NumberInputGroup, NumberInputIncrement } from "@ui-sdk/react/number-input"
import { useState } from "react"
import { t } from "../i18n"
import { Choice, Swatch } from "../parts/Choice"
import { Icon } from "../parts/icons"
import { Row } from "../parts/Preferences"
import { Toggle } from "../parts/Toggle"
import { useGuard } from "../route"
import type { Offer } from "./api"
import { AddressInput, type Part, siteOf } from "./Bookings"
import { isSlug, slugOf } from "./hours"
import { copyLink, w } from "./words"

const BUFFERS = [0, 5, 10, 15, 30, 45, 60, 90, 120]
const NOTICES = [0, 60, 120, 240, 720, 1440, 2880, 10080]
const STEPS = [5, 10, 15, 20, 30, 45, 60, 90, 120]
const PER_DAY = [1, 2, 3, 4, 5, 6, 8, 10]
const LENGTHS = [15, 30, 45, 60]

export function Offers(part: Part) {
  const { setup, state, run, item, onItem, onMessage } = part
  const offer = setup.offers.find((one) => one.id === item)
  if (offer || item === "new") return <OfferForm key={item} {...part} offer={offer} />
  const link = (offer: Offer) => `${siteOf(setup)}/b/${setup.page!.handle}/${offer.slug}`
  const writable = (id: string | null) => id !== null && state.calendars.has(id) && !state.calendars.get(id)!.readOnly
  return (
    <>
      <div className="mb-3 flex items-start gap-6 phone:flex-col phone:gap-3">
        <p className="flex-1 leading-relaxed text-mute">{setup.offers.length ? w.offersText : w.noOffers}</p>
        <button type="button" onClick={() => onItem("new")} className="button primary"><Icon name="plus" />{w.newOffer}</button>
      </div>
      <ul>
        {setup.offers.map((offer) => (
          <li key={offer.id} className="flex min-h-15 items-center gap-3 border-t border-line py-2">
            <button type="button" onClick={() => onItem(offer.id)} className="-ml-2 min-w-0 flex-1 rounded-[7px] px-2 py-1 text-left hover:bg-hover">
              <span className="block truncate font-medium">{offer.title}</span>
              <span className="block truncate text-mute">{w.minutes(offer.minutes)} · /{offer.slug}</span>
              {!writable(offer.calendarId) && <span className="block text-danger">{w.needsCalendar}</span>}
            </button>
            <button type="button" aria-label={`${w.copyLink}: ${offer.title}`} title={w.copyLink} onClick={() => void copyLink(link(offer), onMessage)} className="icon-button"><Icon name="copy" /></button>
            <Toggle label={w.activeName(offer.title)} checked={offer.active} onChange={async (active) => active && !writable(offer.calendarId) ? onMessage(w.needsCalendar) : void ((await run({ action: "saveOffer", offer: { ...offer, active } })) && onMessage(w.failed))} />
          </li>
        ))}
      </ul>
    </>
  )
}

function OfferForm({ setup, state, run, onItem, onMessage, confirm, offer }: Part & { offer?: Offer }) {
  const calendars = [...state.calendars.values()].filter((one) => !one.readOnly)
  const first = setup.offers.length === 0
  const [initial] = useState<Offer>(
    () => offer ?? {
      id: crypto.randomUUID(), slug: first ? slugOf(w.firstOffer) : "", title: first ? w.firstOffer : "", description: "", location: "", minutes: 30, step: 30, before: 0, after: 0, notice: 240, ahead: 60, perDay: null,
      confirm: false, active: true, scheduleId: setup.schedules[0]?.id ?? "", calendarId: calendars[0]?.id ?? null,
    },
  )
  const [edit, setEdit] = useState(initial)
  useGuard(edit !== initial && JSON.stringify(edit) !== JSON.stringify(initial), () => confirm(w.discardTitle, w.discardText, w.discard))
  // The link follows the title until someone types one.
  const [ownSlug, setOwnSlug] = useState(offer !== undefined)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const set = (part: Partial<Offer>) => setEdit((now) => ({ ...now, ...part }))
  const numbers = (values: number[], value: number, name: (n: number) => string) =>
    [...new Set([...values, value])].sort((a, b) => a - b).map((n) => ({ value: String(n), label: name(n) }))
  const pick = (name: "before" | "after" | "notice" | "step", label: string, values: number[], text?: string) => (
    <Row title={label} text={text}>
      <span className="w-48"><Choice label={label} value={String(edit[name])} items={numbers(values, edit[name], (n) => (n ? w.minutes(n) : w.none))} onChange={(next) => set({ [name]: Number(next) })} /></span>
    </Row>
  )
  async function save() {
    if (!edit.title.trim()) return setError(w.titleMissing)
    if (!isSlug(edit.slug)) return setError(w.slugWrong)
    if (setup.offers.some((one) => one.id !== edit.id && one.slug === edit.slug)) return setError(w.slugTaken)
    if (edit.active && !calendars.some(({ id }) => id === edit.calendarId)) return setError(w.needsCalendar)
    setBusy(true)
    const failure = await run({ action: "saveOffer", offer: { ...edit, title: edit.title.trim() } })
    setBusy(false)
    if (failure) return setError(failure === "stale" ? w.slugTaken : w.failed)
    onMessage(w.saved)
    onItem(undefined, true)
  }
  async function remove() {
    if (!(await confirm(w.deleteOffer, w.deleteOfferText(edit.title)))) return
    if (await run({ action: "deleteOffer", id: edit.id })) return setError(w.failed)
    onItem(undefined, true)
  }
  return (
    <form
      noValidate
      onSubmit={(event) => {
        event.preventDefault()
        void save()
      }}
    >
      <Head title={offer ? offer.title : w.newOffer} onBack={() => onItem()} />
      <Field label={w.title}>
        <input value={edit.title} maxLength={200} onChange={(event) => set({ title: event.target.value, ...(!ownSlug && { slug: slugOf(event.target.value) }) })} className="field" />
      </Field>
      <Field label={w.slug}>
        <AddressInput
          label={w.slug}
          prefix={`${siteOf(setup)}/b/${setup.page!.handle}/`} value={edit.slug}
          onChange={(slug) => {
            setOwnSlug(true)
            set({ slug })
          }}
        />
      </Field>
      <Field label={w.description}><textarea value={edit.description} rows={3} maxLength={2000} onChange={(event) => set({ description: event.target.value })} className="field h-auto resize-none py-1.5" /></Field>
      <Field label={w.place} text={w.placeText}><input value={edit.location} maxLength={500} placeholder={w.placeHint} onChange={(event) => set({ location: event.target.value })} className="field" /></Field>
      <div className="mt-5">
        <Row title={w.duration}>
          <div className="flex flex-wrap items-center gap-1.5">
            {LENGTHS.map((n) => <button key={n} type="button" aria-pressed={edit.minutes === n} onClick={() => set({ minutes: n })} className="button bg-side px-2.5 aria-pressed:bg-ink aria-pressed:text-paper">{n}</button>)}
            <Amount label={w.duration} min={5} max={1440} step={5} value={edit.minutes} onChange={(minutes) => set({ minutes })} />
          </div>
        </Row>
        <Row title={w.schedule}><span className="w-48"><Choice label={w.schedule} value={edit.scheduleId} items={setup.schedules.map(({ id, name }) => ({ value: id, label: name }))} onChange={(scheduleId) => set({ scheduleId })} /></span></Row>
        <Row title={w.calendar}>
          <span className="w-48">
            <Choice
              label={w.calendar} value={calendars.some(({ id }) => id === edit.calendarId) ? edit.calendarId! : ""}
              items={[...(calendars.some(({ id }) => id === edit.calendarId) ? [] : [{ value: "", label: w.noCalendar }]), ...calendars.map(({ id, name, color }) => ({ value: id, label: name, mark: <Swatch color={color} /> }))]}
              onChange={(calendarId) => set({ calendarId })}
            />
          </span>
        </Row>
        <Row title={w.confirm} text={w.confirmText}><Toggle label={w.confirm} checked={edit.confirm} onChange={(confirm) => set({ confirm })} /></Row>
      </div>
      <h3 className="mt-6 mb-1 font-semibold">{w.rules}</h3>
      {pick("before", w.before, BUFFERS)}
      {pick("after", w.after, BUFFERS)}
      {pick("notice", w.notice, NOTICES, w.noticeText)}
      {pick("step", w.step, STEPS)}
      <Row title={w.ahead}><Amount label={w.ahead} min={1} max={730} step={1} value={edit.ahead} onChange={(ahead) => set({ ahead })} /></Row>
      <Row title={w.perDay}>
        <span className="w-48"><Choice label={w.perDay} value={String(edit.perDay ?? "none")} items={[{ value: "none", label: w.noLimit }, ...numbers(PER_DAY, edit.perDay ?? 1, String)]} onChange={(next) => set({ perDay: next === "none" ? null : Number(next) })} /></span>
      </Row>
      <Foot error={error} busy={busy} onCancel={() => onItem(undefined, true)} onDelete={offer && (() => void remove())} />
    </form>
  )
}

export function Amount({ label, value, min, max, step, onChange }: { label: string; value: number; min: number; max: number; step: number; onChange: (value: number) => void }) {
  return (
    <NumberInput value={value} min={min} max={max} step={step} onValueChange={(next) => next !== null && onChange(Math.round(next))}>
      <NumberInputGroup className="flex h-7.5 phone:h-10 items-center rounded-[7px] bg-side focus-within:bg-paper focus-within:outline-2 focus-within:outline-ink">
        <NumberInputDecrement aria-label={t.less1(label)} className="grid size-7.5 phone:size-10 place-items-center rounded-[7px] hover:bg-hover">−</NumberInputDecrement>
        <NumberInputControl aria-label={label} className="w-11 bg-transparent text-center outline-0" />
        <NumberInputIncrement aria-label={t.more1(label)} className="grid size-7.5 phone:size-10 place-items-center rounded-[7px] hover:bg-hover">+</NumberInputIncrement>
      </NumberInputGroup>
    </NumberInput>
  )
}

export const Head = ({ title, onBack }: { title: string; onBack: () => void }) => (
  <div className="mb-4 -ml-2 flex items-center gap-1">
    <button type="button" aria-label={w.back} title={w.back} onClick={onBack} className="icon-button"><Icon name="left" /></button>
    <h2 className="truncate text-xl font-semibold tracking-tight">{title}</h2>
  </div>
)

export const Field = ({ label, text, children }: { label: string; text?: string; children: React.ReactNode }) => (
  <label className="mb-3 block">
    <span className="mb-1 block font-medium">{label}</span>
    {children}
    {text && <span className="mt-1 block text-mute">{text}</span>}
  </label>
)

export const Foot = ({ error, busy, onCancel, onDelete }: { error?: string; busy: boolean; onCancel: () => void; onDelete?: () => void }) => (
  <div className="sticky -bottom-4 -mb-4 border-t border-line bg-paper py-3">
    {error && <p role="alert" className="mb-2 text-danger">{error}</p>}
    <div className="flex gap-1.5">
      {onDelete && <button type="button" onClick={onDelete} className="button text-danger">{w.remove}</button>}
      <span className="flex-1" />
      <button type="button" onClick={onCancel} className="button">{w.cancel}</button>
      <button type="submit" disabled={busy} className="button primary">{w.save}</button>
    </div>
  </div>
)
