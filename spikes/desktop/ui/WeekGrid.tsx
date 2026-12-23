import { createParts } from "@ui-sdk/react/primitive"
import { memo, useMemo } from "react"
import type { Ev } from "./snap"
import { type Events, weekGrid } from "./week-grid"

const Parts = createParts(weekGrid, { root: "div", event: "button" })
const DAYS = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
const HUE = {
  work: "bg-work text-work-ink",
  priv: "bg-priv text-priv-ink",
  fam: "bg-fam text-fam-ink",
  ms: "bg-ms text-ms-ink",
}
const clock = (min: number) => `${Math.floor(min / 60)}:${String(min % 60).padStart(2, "0")}`

type Placed = Ev & { lane: number; lanes: number }

function place(events: Events): Placed[] {
  const out: Placed[] = []
  for (let day = 0; day < 7; day++) {
    const list = Object.values(events)
      .filter((ev) => ev.day === day)
      .sort((a, b) => a.startMin - b.startMin || b.endMin - a.endMin)
    let group: Placed[] = []
    let end = -1
    const close = () => {
      const lanes = Math.max(0, ...group.map((ev) => ev.lane + 1))
      for (const ev of group) ev.lanes = lanes
      out.push(...group)
      group = []
    }
    for (const ev of list) {
      if (ev.startMin >= end) close()
      const taken = new Set(group.filter((other) => other.endMin > ev.startMin).map((other) => other.lane))
      let lane = 0
      while (taken.has(lane)) lane++
      group.push({ ...ev, lane, lanes: 1 })
      end = Math.max(end, ev.endMin)
    }
    close()
  }
  return out
}

const EventCard = memo(function EventCard(ev: Placed) {
  return (
    <div
      className="absolute p-px"
      style={{
        left: `${((ev.day + ev.lane / ev.lanes) / 7) * 100}%`,
        width: `${100 / 7 / ev.lanes}%`,
        top: `${(ev.startMin / 1440) * 100}%`,
        height: `${((ev.endMin - ev.startMin) / 1440) * 100}%`,
      }}
    >
      <Parts.Event
        value={ev.id}
        className={`relative flex size-full cursor-grab touch-none flex-col items-start overflow-hidden rounded-[7px] px-2 py-1 text-left text-xs leading-tight select-none hover:shadow-md focus-visible:outline-2 focus-visible:outline-accent data-dragging:z-10 data-dragging:cursor-grabbing data-dragging:shadow-xl motion-safe:data-dragging:transition-transform motion-safe:data-dragging:duration-75 ${HUE[ev.hue]}`}
      >
        <strong className="max-w-full truncate font-semibold">{ev.title}</strong>
        <span className="whitespace-nowrap">
          {clock(ev.startMin)}–{clock(ev.endMin)}
        </span>
        <span data-edge="" className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize" />
      </Parts.Event>
    </div>
  )
})

export function WeekGrid({ events, onChange }: { events: Events; onChange: (events: Events) => void }) {
  const placed = useMemo(() => place(events), [events])
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="grid grid-cols-7 border-b border-line pr-3 pl-13">
        {DAYS.map((day, i) => (
          <div key={day} className="flex h-10 items-center gap-1.5 px-2.5 text-mute">
            <b className={i === 2 ? "grid size-6.5 place-items-center rounded-full bg-accent text-white" : "text-[15px] text-ink"}>
              {21 + i}
            </b>
            {day}
          </div>
        ))}
      </div>
      <div data-scroll="" className="min-h-0 flex-1 overflow-y-scroll" tabIndex={0} role="region" aria-label="Woche">
        <div className="flex h-[1296px]">
          <div className="relative w-13 shrink-0 text-[11.5px] text-mute">
            {Array.from({ length: 23 }, (_, i) => (
              <span key={i} className="absolute right-2 -translate-y-1/2" style={{ top: `${((i + 1) / 24) * 100}%` }}>
                {i + 1}:00
              </span>
            ))}
          </div>
          <Parts.Root events={events} onEventsChange={onChange} className="hours relative flex-1">
            {DAYS.map((day, i) => (
              <i key={day} className="absolute inset-y-0 border-l border-line" style={{ left: `${(i / 7) * 100}%` }} />
            ))}
            {placed.map((ev) => (
              <EventCard key={ev.id} {...ev} />
            ))}
          </Parts.Root>
        </div>
      </div>
    </div>
  )
}
