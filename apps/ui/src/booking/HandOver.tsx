import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog"
import { type ReactNode, useCallback, useEffect, useState } from "react"
import type { Failure } from "../api"
import { viewTz } from "../dates"
import { formatTime } from "../i18n"
import { Choice } from "../parts/Choice"
import type { Booking, Mate } from "./api"
import { Alert, kindOf, popup, problemOf, useSubmit } from "./submit"
import type { Member, Settle, Takers } from "./team"
import { inTz, longDay, w } from "./words"

export type AskTakers = (of: string[]) => Promise<Takers[]>
/** Can still go to someone else. */
export const isOpen = (one: Booking) => (one.status === "pending" || one.status === "accepted") && Date.parse(one.start) > Date.now()

/** Who could take these bookings. Asks again whenever they change. */
function useTakers(ask: AskTakers, ids: string[]) {
  const [found, setFound] = useState<Takers[]>()
  const [failed, setFailed] = useState(false)
  const [again, setAgain] = useState(0)
  const of = ids.join()
  useEffect(() => {
    let current = true
    setFound(undefined)
    setFailed(false)
    void (of ? ask(of.split(",")) : Promise.resolve([])).then((next) => current && setFound(next), () => current && setFailed(true))
    return () => void (current = false)
  }, [ask, of, again])
  return { found, failed, retry: useCallback(() => setAgain((again) => again + 1), []) }
}

const Loading = ({ failed, retry }: { failed: boolean; retry: () => void }) =>
  failed ? <p role="alert" className="text-danger">{w.failed} <button type="button" onClick={retry} className="button ml-1.5 bg-side">{w.retry}</button></p> : <p role="status" className="text-mute">{w.loading}</p>

const when = (one: Booking) => {
  const start = inTz(one.start, viewTz())
  return `${longDay(start)}, ${formatTime(start)}`
}

/** Everyone who is there, whoever leads first. */
export const partyOf = (one: Booking): Mate[] => [...(one.host ? [{ id: one.id, hostId: one.hostId ?? "", host: one.host }] : []), ...(one.mates ?? [])]

/** Gives one booking to someone who is free then. With several people it is about one of them. */
export function HandOver({ booking, ask, onHand, onClose }: { booking: Booking; ask: AskTakers; onHand: (id: string, to: string) => Promise<Failure | undefined>; onClose: () => void }) {
  const party = partyOf(booking)
  const [from, setFrom] = useState(booking.id)
  const { found, failed, retry } = useTakers(ask, [from])
  const [picked, setPicked] = useState<string>()
  const { busy, error, submit } = useSubmit()
  const takers = found?.[0]
  const people = takers?.people ?? []
  const to = people.find(({ id }) => id === picked)?.id ?? people[0]?.id
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className={popup}>
        <DialogTitle className="text-[15px] font-semibold">{w.team.handOverTitle}</DialogTitle>
        <DialogDescription className="mt-1 mb-4 wrap-anywhere text-mute">{booking.title}, {booking.visitor.name}, {when(booking)}. {w.team.handOverText}</DialogDescription>
        <form
          noValidate
          onSubmit={submit(async () => {
            if (!to) return
            const failure = await onHand(from, to)
            if (!failure) return onClose() as undefined
            retry()
            return failure === "stale" ? w.team.changedMeanwhile : failure === "refused" ? w.lockedEvent : problemOf(failure)
          })}
        >
          {party.length > 1 && <Named label={w.team.givesAway}><Choice label={w.team.givesAway} value={from} items={party.map(({ id, host }) => ({ value: id, label: host }))} onChange={setFrom} /></Named>}
          {!found ? <Loading failed={failed} retry={retry} /> : to ? <Named label={w.team.takesOver}><Choice label={w.team.takesOver} value={to} items={people.map(({ id, name }) => ({ value: id, label: name }))} onChange={setPicked} /></Named> : <p>{!takers ? w.outdated : takers.fixed ? w.lockedEvent : w.team.nobodyFree}</p>}
          <Alert text={error} />
          <div className="mt-4 flex justify-end gap-1.5"><DialogClose className="button">{w.cancel}</DialogClose>{(!found || to) && <button type="submit" disabled={busy || !to} className="button primary">{w.team.handOver}</button>}</div>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const Named = ({ label, children }: { label: string; children: ReactNode }) => <div className="mb-3"><span className="mb-1 block font-medium">{label}</span>{children}</div>

const GO_ON = "goOn"
const TURN = "turn"
const CANCEL = "cancel"

/** Someone leaves or is removed. What they still have ahead goes to others first. */
export function Farewell({ person, bookings, ask, onGo, onClose }: { person: Member; /** Theirs, as far as they are open. */ bookings: Booking[]; ask: AskTakers; onGo: (open: Settle[]) => Promise<unknown>; onClose: () => void }) {
  const { found, failed, retry } = useTakers(ask, bookings.map(({ id }) => id))
  const [picked, setPicked] = useState<Record<string, string>>({})
  const { busy, error, submit } = useSubmit()
  const shown = bookings.flatMap((booking) => {
    const takers = found?.find(({ id }) => id === booking.id)
    if (!takers) return []
    const items = [
      ...(takers.goesOn ? [{ value: GO_ON, label: person.you ? w.team.goOnWithoutYou : w.team.goOnWithout(person.name) }] : []),
      ...(takers.someone ? [{ value: TURN, label: w.team.whoseTurn }] : []),
      ...takers.people.map(({ id, name }) => ({ value: id, label: name })),
      // Only whoever leads can call it off, and then it is off for all.
      ...(booking.leadId ? [] : [{ value: CANCEL, label: booking.status === "pending" ? w.decline : w.cancelBooking }]),
    ]
    return [{ booking, takers, items, value: items.find(({ value }) => value === picked[booking.id])?.value ?? items[0]?.value }]
  })
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className="popup fixed inset-0 z-40 m-auto flex h-fit max-h-[calc(100dvh-2rem)] w-140 max-w-[calc(100vw-2rem)] flex-col p-5">
        <DialogTitle className="text-[15px] font-semibold">{person.you ? w.team.leaveTitle : w.team.removeTitle}</DialogTitle>
        <DialogDescription className="mt-1 mb-4 text-mute">{person.you ? w.team.leaveText : w.team.removeText(person.name)}{shown.length > 0 && ` ${w.team.openText}`}</DialogDescription>
        <form
          noValidate className="flex min-h-0 flex-col"
          onSubmit={submit(async () => {
            try {
              await onGo(shown.filter(({ takers }) => !takers.fixed).map(({ booking: { id }, value }) => (value === CANCEL ? { action: "cancel", id } : value === GO_ON ? { action: "goOn", id } : { action: "handOver", id, ...(value !== TURN && { to: value }) })))
            } catch (failure) {
              const kind = kindOf(failure)
              if (kind === "stale") retry()
              return kind === "stale" ? w.team.changedMeanwhile : kind === "invalid" ? w.team.lastAdmin : problemOf(kind)
            }
          })}
        >
          {!found ? <Loading failed={failed} retry={retry} /> : (
            shown.length > 0 && <ul className="min-h-0 overflow-y-auto">
              {shown.map(({ booking, takers, items, value }) => (
                <li key={booking.id} className="flex items-center gap-4 border-t border-line py-2.5 phone:flex-col phone:items-stretch phone:gap-1.5">
                  <div className="min-w-0 flex-1"><div className="truncate font-medium">{booking.title}, {booking.visitor.name}</div><div className="text-mute">{when(booking)}</div></div>
                  {takers.fixed ? <span className="w-52 text-mute phone:w-auto">{person.you ? w.team.staysYours : w.team.staysWith(person.name)}</span> : <span className="w-52 shrink-0 phone:w-full"><Choice label={w.team.whatWith(booking.visitor.name)} value={value} items={items} onChange={(next) => setPicked({ ...picked, [booking.id]: next })} /></span>}
                </li>
              ))}
            </ul>
          )}
          <Alert text={error} />
          <div className="mt-4 flex justify-end gap-1.5"><DialogClose className="button">{w.cancel}</DialogClose><button type="submit" disabled={busy || !found} className="button primary">{person.you ? w.team.leave : w.team.remove}</button></div>
        </form>
      </DialogContent>
    </Dialog>
  )
}
