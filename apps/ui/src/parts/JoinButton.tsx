import type { Meeting, Service } from "../core"
import { t } from "../i18n"
import { joinMeeting } from "../shell"
import { MARKS, signOfService } from "./brands"

/** The colours of the services, dark enough for white text. */
const COLORS: Record<Service, string> = { meet: "bg-[#1a73e8]", teams: "bg-[#5b5fc7]", zoom: "bg-[#0b5cff]", jitsi: "bg-[#5e5e61]" }

export function JoinButton({ meeting: { service, url }, wide }: { meeting: Meeting; wide?: boolean }) {
  return (
    <button type="button" onClick={() => joinMeeting(url)} className={`button h-8.5 text-white hover:brightness-90 ${COLORS[service]} ${wide ? "justify-center" : ""}`}>
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className="size-4.5 shrink-0"><path d={MARKS[signOfService(service)][1]} /></svg>
      {t.joinWith(t.services[service])}
    </button>
  )
}
