import type { ReactNode } from "react"
import type { Ticket } from "../booking/api"
import { inTz, longDay, w } from "../booking/words"
import { formatTime, t } from "../i18n"
import { Sign, type SignName, serviceOfPlace, signOfPlace, signOfService } from "../parts/brands"
import { cityOf } from "../zones"
import { icsOf } from "./ics"
import { calendarLinks, isSafe } from "./links"
import { useWay } from "./way"

export const Fact = ({ icon, children }: { icon: SignName; children: ReactNode }) => <li className="flex items-start gap-2.5"><span className="mt-0.5 text-mute"><Sign name={icon} /></span><span className="min-w-0 wrap-anywhere">{children}</span></li>
export function Heading({ children }: { children: ReactNode }) {
  const Level = useWay().inside ? "h2" : "h1"
  return <Level className="text-2xl font-semibold tracking-tight text-balance wrap-anywhere">{children}</Level>
}

function download(ticket: Ticket) {
  const url = URL.createObjectURL(new Blob([icsOf(ticket)], { type: "text/calendar" }))
  Object.assign(document.createElement("a"), { href: url, download: "booking.ics" }).click()
  setTimeout(() => URL.revokeObjectURL(url), 60_000)
}

/** What was booked. */
export function Summary({ ticket, zone, title, over }: { ticket: Ticket; zone: string; title: string; over: boolean }) {
  const [start, end] = [inTz(ticket.start, zone), inTz(ticket.end, zone)]
  const counts = ticket.status === "accepted" || ticket.status === "pending"
  const link = /^https?:\/\/\S+$/.test(ticket.location)
  const service = serviceOfPlace(ticket.location)
  const chip = "button h-9 border border-edge/60"
  return (
    <>
      <div role="status"><Heading>{title}</Heading></div>
      {ticket.status === "pending" && !over && <p className="mt-1.5 text-mute">{ticket.mail ? w.askedMail(ticket.host) : w.askedText(ticket.host)}</p>}
      {ticket.reason && !counts && <p className="mt-1.5 whitespace-pre-wrap wrap-anywhere">{ticket.reason}</p>}
      {ticket.thanks && counts && !over && <p className="mt-2 leading-relaxed whitespace-pre-wrap wrap-anywhere">{ticket.thanks}</p>}
      <ul className={`my-6 flex flex-col gap-2.5 rounded-xl bg-side p-4 ${counts ? "" : "text-mute line-through"}`}>
        <Fact icon="calendar"><strong className="font-semibold">{longDay(start)}</strong></Fact>
        <Fact icon="clock">{formatTime(start)}–{formatTime(end)} <span className="text-mute">({cityOf(zone)})</span></Fact>
        <Fact icon="user">{[ticket.title, ticket.with, ticket.host].filter(Boolean).join(", ")}</Fact>
        {ticket.visitor.companions?.length ? <Fact icon="people">{ticket.visitor.companions.map(({ name }) => name).join(", ")}</Fact> : null}
        {ticket.call && <Fact icon={signOfService(ticket.call)}>{w.callSoon(t.services[ticket.call])}</Fact>}
        {ticket.location && <Fact icon={signOfPlace(ticket.location)}>{link ? <a href={ticket.location} target="_blank" rel="noopener noreferrer" className="underline underline-offset-2">{service ? t.joinWith(t.services[service]) : ticket.location}</a> : ticket.location}</Fact>}
      </ul>
      {ticket.status === "accepted" && !over && (
        <section aria-label={w.addToCalendar} className="mb-6">
          <h2 className="mb-2 font-medium">{w.addToCalendar}</h2>
          <div className="flex flex-wrap gap-2">
            {calendarLinks(ticket).map(({ name, url }) => <a key={name} href={url} target="_blank" rel="noopener noreferrer" className={chip}>{name}</a>)}
            <button type="button" onClick={() => download(ticket)} className={chip}>{w.file}</button>
          </div>
        </section>
      )}
      {counts && !over && isSafe(ticket.redirect) && <p className="mb-6"><a href={ticket.redirect} rel="noreferrer" className="button primary inline-flex h-10">{w.goOn}</a></p>}
    </>
  )
}
