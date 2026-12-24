import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog"
import { TimeInput } from "@ui-sdk/react/time-input"
import { useState } from "react"
import { type CalendarEvent, convertTime, type Occurrence, viewTz } from "../core"
import { dayOf, minutesOf, timeAt } from "../dates"
import { describeTime } from "../grid/label"
import { nameOfGuest } from "../guests"
import { locale, t } from "../i18n"
import { DateField } from "./DateField"

export type Proposed = { start: string; end: string }
type Props = { event: Occurrence; organizer: CalendarEvent["organizer"]; onSend: (time: Proposed) => Promise<void> }

const utc = (time: string) => `${convertTime(time, viewTz(), "UTC")}:00Z`

/** Asks who invited the user for another time. Nothing here changes by itself. */
export function ProposeDialog({ asked, onClose, onSend }: { asked?: Omit<Props, "onSend">; onClose: () => void; onSend: Props["onSend"] }) {
  return (
    <Dialog open={asked !== undefined} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-92 max-w-[calc(100vw-2rem)] p-5">
        <DialogTitle className="text-[15px] font-semibold">{t.propose.button}</DialogTitle>
        {asked && <Form {...asked} onSend={onSend} />}
      </DialogContent>
    </Dialog>
  )
}

function Form({ event, organizer, onSend }: Props) {
  const [start, setStart] = useState(event.start)
  const [end, setEnd] = useState(event.end)
  const [busy, setBusy] = useState(false)
  const length = (Date.parse(`${end}Z`) - Date.parse(`${start}Z`)) / 60_000
  const past = Date.parse(utc(start)) <= Date.now()
  /** The end moves along. */
  function begin(day: string, time: string) {
    const next = `${day}T${time}`
    setStart(next)
    setEnd(timeAt(day, minutesOf(next) + Math.max(0, length)))
  }
  function finish(time: string) {
    const sameDay = `${dayOf(start)}T${time}`
    setEnd(sameDay > start ? sameDay : timeAt(dayOf(start), minutesOf(sameDay) + 1440))
  }
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(submit) => {
        submit.preventDefault()
        if (busy) return
        setBusy(true)
        void onSend({ start: utc(start), end: utc(end) }).finally(() => setBusy(false))
      }}
    >
      <p className="mt-1 text-mute wrap-anywhere">{event.title || t.untitled}, {describeTime(event)}</p>
      <div className="flex flex-wrap items-center gap-1.5">
        <DateField label={t.startDate} value={dayOf(start)} onChange={(day) => begin(day, start.slice(11))} />
        <TimeInput aria-label={t.startTime} locale={locale} className="segments" value={start.slice(11)} onValueChange={(time) => time && begin(dayOf(start), time)} />
        <span aria-hidden="true">–</span>
        <TimeInput aria-label={t.endTime} locale={locale} className="segments" value={end.slice(11)} onValueChange={(time) => time && finish(time)} />
      </div>
      {past ? <p role="alert" className="text-danger">{t.propose.past}</p> : organizer && <p className="text-mute wrap-anywhere">{t.propose.text(nameOfGuest(organizer))}</p>}
      <div className="mt-1 flex justify-end gap-1.5">
        <DialogClose className="button">{t.cancel}</DialogClose>
        <button type="submit" disabled={busy || past || length <= 0} className="button primary">{t.propose.send}</button>
      </div>
    </form>
  )
}
