import { useCallback, useEffect, useMemo, useState } from "react"
import { Picker } from "../book/Picker"
import type { Range, Where } from "../book/api"
import { Summary } from "../book/Summary"
import { CALLS } from "../calls"
import { viewTz } from "../dates"
import { locale } from "../i18n"
import type { OfferSection } from "../route"
import type { Offer, Page, Ticket } from "./api"
import type { Part } from "./Bookings"
import { cleaned, shownOf, timesOf } from "./draft"
import { w } from "./words"

const WAIT = 400

/** The page for guests with what is not saved yet. */
export function Preview({ draft, page, section, preview, home }: { draft: Offer; page: Page; section: OfferSection; /** Other times are free from there. */ home?: string } & Pick<Part, "preview">) {
  const [sample] = useState(() => {
    const at = new Date(Date.now() + 86_400_000)
    at.setHours(10, 0, 0, 0)
    return at.toISOString()
  })
  const [start, setStart] = useState<string>()
  // The form is only visible once there is a time.
  useEffect(() => setStart(section === "form" ? sample : undefined), [section])
  const now = JSON.stringify(timesOf(draft))
  const [times, setTimes] = useState(now)
  useEffect(() => {
    const timer = setTimeout(() => setTimes(now), WAIT)
    return () => clearTimeout(timer)
  }, [now])
  const load = useCallback((range: Range, minutes?: number, where?: Where) => preview(JSON.parse(times), { ...range, ...(minutes && { minutes }), ...where }), [preview, times, home])
  const about = useMemo(() => ({ name: page.name, offer: shownOf(draft) }), [draft, page.name])
  if (section === "after") {
    const { title, thanks, redirect, confirm, minutes, places } = cleaned(draft)
    const ticket: Ticket = {
      id: draft.id, host: page.name, title: title || w.newOffer, location: places[0]?.text ?? "", placeByGuest: false, call: CALLS.find((call) => call === places[0]?.kind), start: sample, end: new Date(Date.parse(sample) + minutes * 60_000).toISOString(), status: confirm ? "pending" : "accepted", reason: "",
      visitor: { name: w.previewGuest, email: "kim@example.com", notes: "", tz: viewTz(), lang: locale }, handle: page.handle, slug: draft.slug, confirm, companions: 0, mail: true, thanks, redirect,
    }
    return <div inert><Summary ticket={ticket} zone={viewTz()} title={confirm ? w.asked : w.done} over={false} /></div>
  }
  return <Picker load={load} about={about} start={start} onStart={setStart} onBack={() => setStart(undefined)} />
}
