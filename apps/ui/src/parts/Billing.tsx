import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog"
import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from "react"
import { ApiError, type Billing as View, type BillingCommand, type Failure } from "../api"
import { lang, locale, t } from "../i18n"
import { leaveToPay, openPlan, tauri } from "../shell"
import type { Store } from "../store"
import { Panel } from "./Panel"
import { endDay } from "./PlanEnd"
import { Row } from "./Preferences"
import { Tick } from "./Tick"

const b = t.billing
const euros = (cents: number) => new Intl.NumberFormat(locale, { style: "currency", currency: "EUR", minimumFractionDigits: cents % 100 ? 2 : 0 }).format(cents / 100)
const problemOf = (failure: Failure) => (failure === "provider" ? b.away : failure === "invalid" ? b.addressWrong : failure === "stale" ? b.stale : failure === "tooMany" ? b.tooMany : b.failed)
const kindOf = (error: unknown): Failure => (error instanceof ApiError ? error.kind : "unavailable")
const popup = "popup fixed inset-0 z-40 m-auto h-fit max-h-[calc(100dvh-2rem)] w-105 max-w-[calc(100vw-2rem)] overflow-y-auto p-5"

type Props = { store: Store; /** Without one it is about the user alone. */ team?: string; /** Their teams already include everything. */ covered?: boolean; email?: string; onChange: () => void; onMessage: (text: string) => void }

/** Trying, buying and ending a plan. */
export function Billing({ store, team, covered, email, onChange, onMessage }: Props) {
  const [view, setView] = useState<View>()
  const [failed, setFailed] = useState(false)
  const [again, setAgain] = useState(0)
  const [busy, setBusy] = useState(false)
  const [asking, setAsking] = useState<"buy" | "cancel">()
  const [interval, setInterval] = useState<"month" | "year">("month")

  /** Until the server has asked the payment service, however often it is looked at meanwhile. */
  const coming = useRef<"paid" | "back">(undefined)
  const plan = useRef<string>(undefined)
  const show = (next: View) => {
    setView(next)
    if (plan.current && plan.current !== next.plan) onChange()
    plan.current = next.plan
  }

  /** Resolves to what went wrong. */
  async function run(command: BillingCommand): Promise<string | undefined> {
    setBusy(true)
    try {
      const next = await store.billing(team, command)
      if (next.url) return void leaveToPay(next.url, team)
      show(next)
    } catch (error) {
      if (kindOf(error) === "stale") setAgain((again) => again + 1)
      return problemOf(kindOf(error))
    } finally {
      setBusy(false)
    }
  }
  const act = async (command: BillingCommand) => {
    const problem = await run(command)
    if (problem) onMessage(problem)
  }

  useEffect(() => {
    let current = true
    // Only the payment page leads here with this. It does not prove anything, so the server asks there.
    const query = new URLSearchParams(location.search)
    const from = query.has("paid") ? "paid" : query.has("back") ? "back" : undefined
    if (from) {
      coming.current = from
      history.replaceState(null, "", location.pathname)
    }
    store.billing(team, coming.current && { action: "refresh" }).then(
      (next) => {
        if (!current) return
        const from = coming.current
        coming.current = undefined
        show(next)
        setFailed(false)
        if (from) onChange()
        if (from === "paid") onMessage(next.bought ? b.thanks : b.pending)
      },
      () => current && setFailed(true),
    )
    return () => void (current = false)
  }, [store, team, again])
  // The page of the payment service is open elsewhere.
  useEffect(() => {
    const look = () => setAgain((again) => again + 1)
    addEventListener("focus", look)
    return () => removeEventListener("focus", look)
  }, [])

  if (!view) return failed ? <p role="alert" className="mt-4 text-mute">{b.failed} <button type="button" onClick={() => setAgain(again + 1)} className="button ml-1.5 inline-flex bg-side">{b.retry}</button></p> : null
  const { bought, price, people, offer, terms = {} } = view
  const outside = (work: () => void) => (tauri ? () => openPlan(team) : work)
  const invoices = (
    <Row title={b.invoices} text={b.invoicesText}>
      <button type="button" disabled={busy} onClick={outside(() => void act({ action: "manage" }))} className="button bg-side">{b.open}</button>
    </Row>
  )
  const past = view.invoices && !bought && <div className="mt-4 rounded-xl border border-line px-5 py-1 phone:px-4">{invoices}</div>
  if (view.given && !bought) return <>{team && <p className="mt-4 text-mute">{b.given}</p>}{past}</>
  if (covered && !bought) return past || null
  const name = t.planNames[offer]
  const net = offer === "team" ? `${b.net} ${b.oneTeam}` : b.net
  const total = (every: "month" | "year", seats: number) => (offer === "team" ? b.sums[every](seats, euros(price[every]), euros(price[every] * seats)) : b.prices[every](euros(price[every])))

  return (
    <>
      {bought ? (
        <Panel title={b.title} text={`${name}, ${total(bought.interval, bought.seats)}`}>
          <div className="px-5 py-1 phone:px-4">
            {bought.failed && <p role="alert" className="border-b border-line py-3 text-danger">{b.unpaid}</p>}
            <Row title={bought.ending ? b.endsOn(endDay(bought.until)) : b.nextOn(endDay(bought.until))} text={bought.ending ? b.endsText : offer === "team" ? b.seatsText : undefined}>
              {bought.ending
                ? <button type="button" disabled={busy} onClick={() => void act({ action: "resume" })} className="button bg-side">{b.resume}</button>
                : <button type="button" disabled={busy} onClick={() => setAsking("cancel")} className="button bg-side">{b.cancel}</button>}
            </Row>
            {invoices}
          </div>
        </Panel>
      ) : (view.sells || view.trial || view.canTry) && (
        <Panel title={name} text={view.trial ? b.tryingUntil(endDay(view.trial)) : view.trialOver ? b.tryingOver : offer === "team" ? b.teamText : b.proText}>
          <div className="px-5 py-1 phone:px-4">
            {view.sells && (
              <Row title={total(interval, people)} text={net}>
                <SegmentedControl aria-label={b.interval} value={interval} onValueChange={(next) => next && setInterval(next as "month" | "year")} className="flex gap-0.5 rounded-[9px] bg-hover p-0.5">
                  {(["month", "year"] as const).map((every) => (
                    <SegmentedControlItem key={every} value={every} className="h-6.5 cursor-pointer rounded-[7px] px-3 font-medium text-mute data-checked:bg-raised data-checked:text-ink data-checked:shadow-sm phone:h-9">{b.intervals[every]}</SegmentedControlItem>
                  ))}
                </SegmentedControl>
              </Row>
            )}
            <div className="flex flex-wrap items-center gap-1.5 border-t border-line py-3 first:border-t-0">
              {view.sells && <button type="button" disabled={busy} onClick={outside(() => setAsking("buy"))} className="button primary">{b.buy(name)}</button>}
              {view.canTry && <button type="button" disabled={busy} onClick={() => void act({ action: "try" })} className="button bg-side">{b.try}</button>}
              {view.canTry && <span className="text-mute">{b.tryText}</span>}
            </div>
          </div>
        </Panel>
      )}
      {past}
      <Ask open={asking === "buy"} title={b.buy(name)} text={`${total(interval, people)}. ${net}`} onClose={() => setAsking(undefined)}>
        <BuyForm email={email} busy={busy} terms={terms[lang] ?? terms.en ?? Object.values(terms)[0]} onBuy={(address) => run({ action: "buy", interval, address, business: true })} />
      </Ask>
      <Ask open={asking === "cancel"} title={b.cancelTitle(name)} text={bought ? b.cancelText(endDay(bought.until)) : ""} onClose={() => setAsking(undefined)}>
        <div className="flex justify-end gap-1.5">
          <DialogClose className="button">{b.keep}</DialogClose>
          <button type="button" disabled={busy} onClick={() => void act({ action: "cancel" }).then(() => setAsking(undefined))} className="button primary">{b.cancel}</button>
        </div>
      </Ask>
    </>
  )
}

const Ask = ({ open, title, text, onClose, children }: { open: boolean; title: string; text: string; onClose: () => void; children: ReactNode }) => (
  <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
    <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
    <DialogContent className={popup}>
      <DialogTitle className="text-[15px] font-semibold">{title}</DialogTitle>
      <DialogDescription className="mt-1 mb-4 leading-relaxed text-mute">{text}</DialogDescription>
      {children}
    </DialogContent>
  </Dialog>
)

type Address = Extract<BillingCommand, { action: "buy" }>["address"]

/** What an invoice needs. It goes on to the payment service and is not kept. */
function BuyForm({ email, busy, terms, onBuy }: { email?: string; busy: boolean; terms?: string; onBuy: (address: Address) => Promise<string | undefined> }) {
  const [address, setAddress] = useState<Address>({ company: "", street: "", postcode: "", city: "", email: email ?? "" })
  const [business, setBusiness] = useState(false)
  const [error, setError] = useState<string>()
  async function submit(event: FormEvent) {
    event.preventDefault()
    const clean = Object.fromEntries(Object.entries(address).map(([name, text]) => [name, text.trim()])) as Address
    clean.email = clean.email.toLowerCase()
    if (Object.values(clean).some((text) => !text) || !/^\d{5}$/.test(clean.postcode) || !/^[^\s@]+@[^\s@]+$/.test(clean.email)) return setError(b.addressWrong)
    if (!business) return setError(b.businessMissing)
    setError(await onBuy(clean))
  }
  const field = (name: keyof Address, autoComplete: string, more?: object) => (
    <label className="mb-3 block min-w-0 flex-1">
      <span className="mb-1 block font-medium">{b.fields[name]}</span>
      <input value={address[name]} autoComplete={autoComplete} maxLength={150} onChange={(event) => setAddress({ ...address, [name]: event.target.value })} className="field" {...more} />
    </label>
  )
  return (
    <form noValidate onSubmit={(event) => void submit(event)}>
      {field("company", "organization")}
      {field("street", "street-address")}
      <div className="flex gap-3">
        <div className="w-28">{field("postcode", "postal-code", { inputMode: "numeric", maxLength: 5 })}</div>
        {field("city", "address-level2")}
      </div>
      {field("email", "email", { type: "email" })}
      <p className="mb-3 text-mute">{b.onlyGermany}</p>
      <Tick label={b.business} checked={business} onChange={() => setBusiness(!business)}><span className="leading-snug">{b.business}</span></Tick>
      {terms && <p className="mt-3 text-mute">{b.termsNote} <a href={terms} target="_blank" rel="noopener noreferrer" className="underline underline-offset-2 hover:text-ink">{b.terms}</a></p>}
      {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      <div className="mt-4 flex justify-end gap-1.5">
        <DialogClose className="button">{b.back}</DialogClose>
        <button type="submit" disabled={busy} className="button primary">{b.pay}</button>
      </div>
    </form>
  )
}
