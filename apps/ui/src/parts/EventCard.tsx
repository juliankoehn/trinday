import type { ReactNode } from "react"
import type { Calendar } from "../api"
import type { Fixed } from "../connections"
import type { Answer, CalendarEvent, Occurrence } from "../core"
import { describeTime } from "../grid/label"
import { nameOfGuest } from "../guests"
import { t } from "../i18n"
import { describeMinutes } from "../reminders"
import { placeOf, showOnMap } from "../shell"
import { Icon, type IconName } from "./icons"
import { JoinButton } from "./JoinButton"
import { AnswerButtons, GuestList, summaryOf } from "./Guests"

type Props = { event: Occurrence; repeats?: string; /** The time where it takes place, if that is another zone. */ elsewhere?: string; calendar?: Calendar; organizer?: CalendarEvent["organizer"]; /** Why it cannot be changed. */ fixed?: Fixed; onAnswer?: (answer: Answer) => void; /** Missing where the provider knows no such thing. */ onPropose?: () => void; onEdit: () => void; onDelete: () => void }

const Row = ({ icon, children }: { icon?: IconName; children: ReactNode }) => (
  <div className="grid grid-cols-[1rem_1fr] gap-x-4">
    <span className="pt-px text-mute">{icon && <Icon name={icon} />}</span>
    <div className="min-w-0 wrap-anywhere">{children}</div>
  </div>
)

export function EventCard({ event, repeats, elsewhere, calendar, organizer, fixed, onAnswer, onPropose, onEdit, onDelete }: Props) {
  const { meeting, location, notes, reminders, guests, answer } = event
  const invitation = fixed === "invitation"
  const place = placeOf(location)
  return (
    <>
      {fixed && !invitation ? <div className="h-4" /> : <div className="flex justify-end gap-0.5 px-2 pt-2">
        {!fixed && <button type="button" aria-label={t.event} title={t.event} onClick={onEdit} className="icon-button"><Icon name="edit" /></button>}
        <button type="button" aria-label={t.delete} title={t.delete} onClick={onDelete} className="icon-button"><Icon name="trash" /></button>
      </div>}
      <div className="flex flex-col gap-3.5 px-5 pt-1 pb-5">
        <div className="grid grid-cols-[1rem_1fr] gap-x-4">
          <span data-color={event.color ?? calendar?.color ?? "gray"} className="mt-1.5 size-3.5 rounded-sm bg-(--tone)" />
          <div className="min-w-0">
            <h2 className="line-clamp-3 text-xl leading-snug font-medium wrap-anywhere">{event.title || t.untitled}</h2>
            <p className="mt-0.5">{describeTime(event)}</p>
            {elsewhere && <p className="text-mute">{elsewhere}</p>}
            {repeats && <p className="text-mute">{repeats}</p>}
          </div>
        </div>
        {meeting && (
          <Row icon="video">
            <div className="-mt-1.5"><JoinButton meeting={meeting} /></div>
            <p className="mt-1.5 truncate text-mute">{meeting.url.replace(/^https:\/\//, "")}</p>
          </Row>
        )}
        {location && location !== meeting?.url && (
          <Row icon="pin">
            <p className="whitespace-pre-line">{location}</p>
            {place && <button type="button" onClick={() => showOnMap(place)} className="mt-0.5 rounded-sm text-mute underline underline-offset-2 hover:text-ink">{t.showOnMap}</button>}
          </Row>
        )}
        {notes && notes !== meeting?.url && <Row icon="notes"><p className="max-h-32 overflow-y-auto whitespace-pre-wrap">{notes}</p></Row>}
        {(guests.length > 0 || organizer) && (
          <Row icon="people">
            {organizer && <p title={organizer.email}>{t.invitedBy(nameOfGuest(organizer))}</p>}
            {guests.length > 0 && <><p className={organizer ? "mt-1.5 text-mute" : ""}>{t.guestCount(guests.length)}<span className="text-mute"> · {summaryOf(guests)}</span></p><GuestList guests={guests} /></>}
          </Row>
        )}
        {reminders.length > 0 && <Row icon="bell">{reminders.map((minutes) => <p key={minutes}>{describeMinutes(minutes, event.allDay)}</p>)}</Row>}
        {event.done !== null && <Row icon="tasks">{event.done ? t.taskDone : t.task}</Row>}
        {(event.free || event.private) && <Row icon={event.private ? "lock" : "clock"}>{[event.private && t.private, event.free && t.free].filter(Boolean).join(" · ")}</Row>}
        {calendar && <Row icon="calendar">{calendar.name}</Row>}
        {invitation && answer && onAnswer && (
          <div className="-mx-5 -mb-5 flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-line px-5 py-3">
            <p className="font-medium">{answer === "open" ? t.willYouCome : t.invitationIs[answer]}</p>
            <AnswerButtons value={answer} onAnswer={onAnswer} />
            {onPropose && <button type="button" onClick={onPropose} className="button -ml-3"><Icon name="clock" />{t.propose.button}</button>}
          </div>
        )}
        {fixed && !invitation && <p className="border-t border-line pt-3 text-mute">{t.fixed[fixed]}</p>}
      </div>
    </>
  )
}
