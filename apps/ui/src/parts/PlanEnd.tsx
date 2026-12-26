import { RadioGroup } from "@ui-sdk/react/radio"
import { useEffect, useState } from "react"
import type { Included, PlanChoice } from "../api"
import type { Offer } from "../booking/api"
import { format, t } from "../i18n"
import type { State, Store } from "../store"
import { Option } from "./Option"
import { Panel } from "./Panel"

const p = t.planEnd
const DAYS = 3
/** The same day the mail about it says. */
export const endDay = (until: string) => format(new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date(until)), { day: "numeric", month: "long", year: "numeric" })
export const isSoon = (until: string | null | undefined): until is string => Boolean(until) && Date.parse(until!) > Date.now() && Date.parse(until!) - Date.now() < DAYS * 86_400_000
/** What keeps a booking type from going on without a plan. */
export const needsOf = (offer: Offer) => [(offer.before > 0 || offer.after > 0) && t.planBuffers, offer.travel && t.planTravel, offer.questions.length > 0 && t.planQuestions].filter((need): need is string => Boolean(need))

/** What pauses without a plan, and what is to go on. */
export function PlanEnd({ included, state, store, onChange, onMessage }: { included: Included; state: State; store: Store; onChange: (next: Included) => void; onMessage: (text: string) => void }) {
  const [offers, setOffers] = useState<Offer[]>()
  const [busy, setBusy] = useState(false)
  const { until, paused, pausing, fits } = included
  const now = paused.offers.length + paused.copies.length > 0
  const some = pausing.offers.length + pausing.copies.length > 0 && (now || until !== null)
  useEffect(() => {
    if (!some) return
    let gone = false
    store.booking().then((setup) => !gone && setOffers(setup.offers.filter(({ active }) => active)), () => undefined)
    return () => {
      gone = true
    }
  }, [store, some, included])
  if (!some) return null

  async function choose(choice: PlanChoice) {
    setBusy(true)
    try {
      onChange(await store.choosePlan(choice))
    } catch {
      onMessage(t.billing.failed)
    } finally {
      setBusy(false)
    }
  }
  // Two calendars that copy to each other go on together.
  const pairs: { source: string; target: string; both: boolean }[] = []
  for (const { sources, target } of state.mirrors) {
    for (const source of sources) {
      const back = pairs.find((pair) => pair.source === target && pair.target === source)
      if (back) back.both = true
      else if (state.calendars.has(source) && state.calendars.has(target)) pairs.push({ source, target, both: false })
    }
  }
  const goesOn = pairs.find(({ source, target }) => !pausing.copies.some((copy) => copy.source === source && copy.target === target))
  const idOf = ({ source, target }: { source: string; target: string }) => `${source} ${target}`
  return (
    <Panel title={now ? p.nowTitle : p.soonTitle(endDay(until!))} text={p.text}>
      <div className="flex flex-col gap-5 px-5 py-4 phone:px-4">
        {pausing.offers.length > 0 && offers && (
          <RadioGroup aria-label={p.offer} value={fits.find((id) => !pausing.offers.includes(id)) ?? ""} disabled={busy || state.status !== "ready"} onValueChange={(id) => id && void choose({ action: "keepOffer", id })} className="flex flex-col gap-2">
            <span className="font-medium">{p.offer}</span>
            {offers.map((offer) => {
              const needs = needsOf(offer)
              return <Option key={offer.id} value={offer.id} name={offer.title} disabled={!fits.includes(offer.id)} text={needs.length > 0 && p.needs(needs.join(", "))} />
            })}
            {fits.length === 0 && <p className="leading-relaxed text-mute">{p.noneFits}</p>}
          </RadioGroup>
        )}
        {pausing.copies.length > 0 && pairs.length > 0 && (
          <RadioGroup aria-label={p.copy} value={goesOn ? idOf(goesOn) : ""} disabled={busy || state.status !== "ready"} onValueChange={(id) => {
            const pair = pairs.find((pair) => idOf(pair) === id)
            if (pair) void choose({ action: "keepCopy", source: pair.source, target: pair.target })
          }} className="flex flex-col gap-2">
            <span className="font-medium">{p.copy}</span>
            {pairs.map((pair) => {
              const [from, to] = [state.calendars.get(pair.source)!.name, state.calendars.get(pair.target)!.name]
              return <Option key={idOf(pair)} value={idOf(pair)} name={pair.both ? p.both(from, to) : t.mirrorPair(from, to)} />
            })}
          </RadioGroup>
        )}
      </div>
    </Panel>
  )
}

/** Once for each end, and only when something pauses. */
export function PlanNotice({ included, onOpen }: { included?: Included; onOpen: () => void }) {
  const [seen, setSeen] = useState(() => localStorage.getItem("planEnd"))
  if (!included || !isSoon(included.until) || seen === included.until) return null
  const { until, pausing } = included
  if (pausing.offers.length + pausing.copies.length === 0) return null
  const close = () => {
    localStorage.setItem("planEnd", until)
    setSeen(until)
  }
  const title = p.notice(endDay(until))
  return (
    <section aria-label={title} className="popup p-4">
      <h2 className="font-semibold">{title}</h2>
      <p className="mt-0.5 leading-relaxed text-mute">{[pausing.offers.length > 0 && p.offers(pausing.offers.length), pausing.copies.length > 0 && p.copies(pausing.copies.length)].filter(Boolean).join(" ")} {p.nothingLost}</p>
      <div className="mt-3 flex justify-end gap-1.5">
        <button type="button" onClick={close} className="button">{p.fine}</button>
        <button type="button" onClick={() => {
          close()
          onOpen()
        }} className="button primary">{p.look}</button>
      </div>
    </section>
  )
}

export const PausedBadge = () => <span className="shrink-0 rounded-[5px] bg-hover px-1.5 py-0.5 text-xs font-medium">{p.paused}</span>
