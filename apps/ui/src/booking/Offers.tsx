import { NumberInput, NumberInputControl, NumberInputDecrement, NumberInputGroup, NumberInputIncrement } from "@ui-sdk/react/number-input"
import { t } from "../i18n"
import { Icon } from "../parts/icons"
import { Toggle } from "../parts/Toggle"
import type { Offer } from "./api"
import { type Part, siteOf } from "./Bookings"
import { copyLink, w } from "./words"

export function Offers(part: Part) {
  const { setup, state, run, onItem, onMessage } = part
  const link = (offer: Offer) => `${siteOf(setup)}/b/${setup.page!.handle}/${offer.slug}`
  /** A member only looks at them. */
  const fixed = setup.team?.team.role === "member"
  const usable = (offer: Offer) => offer.who !== undefined || writable(offer.calendarId)
  const writable = (id: string | null) => id !== null && state.calendars.has(id) && !state.calendars.get(id)!.readOnly
  return (
    <>
      <Top title={w.tabs.offers} text={setup.offers.length ? w.offersText : w.noOffers} add={w.newOffer} onAdd={fixed ? undefined : () => onItem("new")} />
      <ul className={TILES}>
        {setup.offers.map((offer) => (
          <li key={offer.id} className={`${TILE} flex items-center gap-1.5 pr-4`}>
            <button type="button" disabled={fixed} onClick={() => onItem(offer.id)} className="min-w-0 flex-1 self-stretch rounded-xl py-3.5 pl-4 text-left">
              <span className="block truncate font-medium">{offer.title}</span>
              <span className="block truncate text-mute">{(offer.lengths.length ? offer.lengths : [offer.minutes]).map((n) => w.minutes(n)).join(", ")} · /{offer.slug}</span>
              {!usable(offer) && <span className="block text-danger">{w.needsCalendar}</span>}
            </button>
            <button type="button" aria-label={`${w.copyLink}: ${offer.title}`} title={w.copyLink} onClick={() => void copyLink(link(offer), onMessage)} className="icon-button"><Icon name="copy" /></button>
            {fixed ? !offer.active && <span className="text-mute">{w.hidden}</span> : <Toggle label={w.activeName(offer.title)} checked={offer.active} onChange={async (active) => {
              if (active && !usable(offer)) return onMessage(w.needsCalendar)
              const failure = await run({ action: "saveOffer", offer: { ...offer, active }, was: offer })
              if (failure) onMessage(failure === "plan" ? w.planLimit : w.failed)
            }} />}
          </li>
        ))}
      </ul>
    </>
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

/** As many next to each other as there is room for. */
export const TILES = "grid gap-3 @2xl:grid-cols-[repeat(auto-fill,minmax(20rem,1fr))]"
export const TILE = "rounded-xl border border-line hover:border-edge"

export const Top = ({ title, text, add, onAdd }: { title: string; text: string; add: string; onAdd?: () => void }) => (
  <div className="mb-5 flex items-start gap-6 phone:flex-col phone:gap-3">
    <div className="min-w-0 flex-1"><h2 className="mb-1 text-xl font-semibold tracking-tight">{title}</h2><p className="max-w-160 leading-relaxed text-mute">{text}</p></div>
    {onAdd && <button type="button" onClick={onAdd} className="button primary"><Icon name="plus" />{add}</button>}
  </div>
)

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
