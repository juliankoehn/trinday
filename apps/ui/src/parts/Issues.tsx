import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog"
import type { CalendarEvent } from "../core"
import { dayOf } from "../dates"
import { describeTime } from "../grid/label"
import { nameOfGuest } from "../guests"
import { format, t } from "../i18n"
import { describeMinutes } from "../reminders"
import { describeRule } from "../rule"
import { sameEvent, type State, type Step } from "../store"
import { cityOf } from "../zones"
import { zoneOf } from "../when"
import { Swatch } from "./Choice"

type Side = CalendarEvent | null

/** What the two versions only need to name when they differ. */
const details: ((event: CalendarEvent) => string)[] = [
  ({ reminders, when }) => `${t.reminder}: ${reminders.map((minutes) => describeMinutes(minutes, when.kind === "allDay")).join(", ") || t.noReminder}`,
  ({ color }) => `${t.color}: ${color ? (t.colors[color as keyof typeof t.colors] ?? color) : t.calendarColor}`,
  ({ free }) => `${t.showAs}: ${free ? t.free : t.busy}`,
  (event) => `${t.visibility}: ${event.private ? t.private : t.normal}`,
  ({ task }) => (task ? [task.done ? t.taskDone : t.task, task.due && t.dueOn(format(task.due, { day: "numeric", month: "short" })), t.duration(task.minutes)].filter(Boolean).join(" · ") : ""),
  ({ guests = [] }) => (guests.length ? `${t.guests}: ${guests.map((guest) => nameOfGuest(guest) + (guest.optional ? ` (${t.optional})` : "")).join(", ")}` : ""),
  ({ answer }) => (answer ? t.invitationIs[answer] : ""),
  ({ when }) => (when.kind === "timed" ? `${t.zone}: ${cityOf(when.tz)}` : ""),
]

function Version({ name, event, other, state }: { name: string; event: Side; other: Side; state: State }) {
  const calendar = event && state.calendars.get(event.calendarId)
  const { start, end, kind } = event?.when ?? { start: "", end: "", kind: "timed" }
  const dates = (side: Side) => JSON.stringify(side?.exceptions ?? [])
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-1 rounded-[10px] bg-side p-3">
      <span className="text-mute">{name}</span>
      {event ? (
        <>
          <strong className="text-sm leading-snug font-semibold wrap-anywhere">{event.title || t.untitled}</strong>
          <span>{describeTime({ start, end, allDay: kind === "allDay" })}</span>
          {event.rule && <span>{describeRule(event.rule, dayOf(start), zoneOf(event.when))}</span>}
          {event.exceptions.length > 0 && dates(event) !== dates(other) && <span>{t.changedDates(event.exceptions.length)}</span>}
          {event.location && <span className="wrap-anywhere">{event.location}</span>}
          {event.notes && <span className="line-clamp-4 whitespace-pre-wrap text-mute">{event.notes}</span>}
          {other && details.filter((detail) => detail(event) !== detail(other)).map((detail) => detail(event) && <span key={detail(event)}>{detail(event)}</span>)}
          {calendar && <span className="flex items-center gap-2 text-mute"><Swatch color={calendar.color} />{calendar.name}</span>}
        </>
      ) : <strong className="font-semibold">{t.isDeleted}</strong>}
    </div>
  )
}

type Props = { open: boolean; issue?: Step; state: State; onClose: () => void; onResolve: (id: string, choice: "mine" | "theirs") => void }

/** Asks about one issue after the other. */
export function Issues({ open, issue, state, onClose, onResolve }: Props) {
  const conflict = issue?.issue === "conflict"
  const events = [...(issue?.events ?? [])].filter(([, edit]) => !conflict || (edit.theirs !== undefined && !sameEvent(edit.merged, edit.theirs)))
  const calendars = conflict ? [] : [...(issue?.calendars.values() ?? [])]
  return (
    <Dialog open={open && issue !== undefined} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className="popup fixed inset-0 z-40 m-auto flex h-fit max-h-[85vh] w-130 max-w-[calc(100vw-2rem)] flex-col p-5">
        <DialogTitle className="text-[15px] font-semibold">{conflict ? t.conflict : t.refusedTitle}</DialogTitle>
        <DialogDescription className="mt-1 mb-4 text-mute">{conflict ? t.conflictText : t.refusedText}</DialogDescription>
        <div className="flex min-h-0 flex-col gap-2 overflow-y-auto">
          {events.map(([id, edit]) => {
            const mine = state.events.get(id) ?? null
            const theirs = edit.theirs ?? null
            return (
              <div key={id} className="flex gap-2">
                <Version name={t.mine} event={mine} other={theirs} state={state} />
                {conflict && <Version name={t.theirs} event={theirs} other={mine} state={state} />}
              </div>
            )
          })}
          {calendars.map(({ base, mine }) => <p key={(mine ?? base)?.id} className="rounded-[10px] bg-side p-3">{t.calendar}: {(mine ?? base)?.name}</p>)}
        </div>
        <div className="mt-4 flex justify-end gap-1.5">
          <DialogClose className="button mr-auto -ml-2">{t.later}</DialogClose>
          <button type="button" onClick={() => onResolve(issue!.id, "theirs")} className="button bg-side">{conflict ? t.takeTheirs : t.discard}</button>
          <button type="button" onClick={() => onResolve(issue!.id, "mine")} className="button primary">{conflict ? t.keepMine : t.retry}</button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
