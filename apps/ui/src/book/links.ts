import type { Ticket } from "../booking/api"

export const isSafe = (url: string) => url.startsWith("https://")
const compact = (time: string) => new Date(time).toISOString().replace(/[-:]|\.\d+/g, "")
export const summaryOf = ({ title, host }: Pick<Ticket, "title" | "host">) => `${title} · ${host}`

/** Pages of others that open with the event filled in. */
export function calendarLinks(ticket: Ticket) {
  const text = summaryOf(ticket)
  // Their own number or address is nobody else's business.
  const location = ticket.placeByGuest ? "" : ticket.location
  const google = new URLSearchParams({ action: "TEMPLATE", text, dates: `${compact(ticket.start)}/${compact(ticket.end)}`, location })
  const outlook = new URLSearchParams({ path: "/calendar/action/compose", rru: "addevent", subject: text, startdt: new Date(ticket.start).toISOString(), enddt: new Date(ticket.end).toISOString(), location })
  // Outlook shows a plus as it is.
  const query = outlook.toString().replaceAll("+", "%20")
  return [
    { name: "Google", url: `https://calendar.google.com/calendar/render?${google}` },
    { name: "Outlook", url: `https://outlook.live.com/calendar/0/deeplink/compose?${query}` },
    { name: "Microsoft 365", url: `https://outlook.office.com/calendar/0/deeplink/compose?${query}` },
  ]
}
