import type { Ticket } from "../booking/api"
import { summaryOf } from "./links"

const escaped = (text: string) => text.replace(/[\\;,]/g, "\\$&").replace(/\r?\n/g, "\\n")
const stamp = (time: string | number) => new Date(time).toISOString().replace(/[-:]|\.\d+/g, "")

/** Lines have to stay short, counted in bytes. */
function fold(line: string) {
  const lines = [""]
  let size = 0
  for (const char of line) {
    const bytes = new TextEncoder().encode(char).length
    if (size + bytes > 73) {
      lines.push("")
      size = 0
    }
    lines[lines.length - 1] += char
    size += bytes
  }
  return lines.join("\r\n ")
}

export const icsOf = (ticket: Ticket, now = Date.now()) =>
  [
    "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Trinday//Booking//EN", "BEGIN:VEVENT",
    `UID:${ticket.id}@trinday`, `DTSTAMP:${stamp(now)}`, `DTSTART:${stamp(ticket.start)}`, `DTEND:${stamp(ticket.end)}`,
    `SUMMARY:${escaped(summaryOf(ticket))}`, ...(ticket.location ? [`LOCATION:${escaped(ticket.location)}`] : []),
    "END:VEVENT", "END:VCALENDAR", "",
  ].map(fold).join("\r\n")
