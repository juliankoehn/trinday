import { createParts } from "@ui-sdk/react/primitive"
import { memo, useLayoutEffect, useMemo, useRef } from "react"
import { type Bar, layoutWeek, type Piece } from "./layout"
import { DAY } from "./snap"
import { type Events, weekGrid } from "./week-grid"

const Parts = createParts(weekGrid, { root: "div", surface: "div", event: "button", tail: "div" })
const DAYS = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
const ROW = 26
const HUE = {
  work: "bg-work text-work-ink",
  priv: "bg-priv text-priv-ink",
  fam: "bg-fam text-fam-ink",
  ms: "bg-ms text-ms-ink",
}
const CARD =
  "relative flex size-full cursor-grab touch-none overflow-hidden text-left text-xs leading-tight select-none hover:shadow-md focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent data-dragging:z-10 data-dragging:cursor-grabbing data-dragging:shadow-xl motion-safe:data-dragging:transition-transform motion-safe:data-dragging:duration-75"

const clock = (min: number) => `${Math.floor(min / 60) % 24}:${String(min % 60).padStart(2, "0")}`
const pct = (part: number, of: number) => `${(part / of) * 100}%`

const PieceCard = memo(function PieceCard({ id, ev, day, from, to, lane, lanes }: Omit<Piece, "key"> & { id: string }) {
  const rest = id !== ev.id
  return (
    <div
      className="absolute p-px"
      style={{ left: pct(day + lane / lanes, 7), width: pct(1 / lanes, 7), top: pct(from, DAY), height: pct(to - from, DAY) }}
    >
      <Parts.Event
        value={id}
        className={`${CARD} flex-col items-start rounded-[7px] px-2 py-1 ${rest ? "rounded-t-none" : ""} ${ev.endMin > DAY && !rest ? "rounded-b-none" : ""} ${HUE[ev.hue]}`}
      >
        <strong className="max-w-full truncate font-semibold">{ev.title}</strong>
        <span className="whitespace-nowrap">
          {lanes === 1 ? `${clock(ev.startMin)}–${clock(ev.endMin)}` : clock(ev.startMin)}
        </span>
        {(rest || ev.endMin <= DAY) && <span data-edge="" className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize" />}
      </Parts.Event>
    </div>
  )
})

const BarCard = memo(function BarCard({ ev, first, last, before, after, row }: Bar) {
  return (
    <div className="absolute p-px" style={{ left: pct(first, 7), width: pct(last - first + 1, 7), top: row * ROW, height: ROW }}>
      <Parts.Event
        value={ev.id}
        data-bar=""
        className={`${CARD} items-center gap-1.5 px-2 ${before ? "" : "rounded-l-[7px]"} ${after ? "" : "rounded-r-[7px]"} ${HUE[ev.hue]}`}
      >
        <strong className="truncate font-semibold">{ev.title}</strong>
        {ev.days === undefined && <span className="shrink-0">{clock(ev.startMin)}</span>}
        {ev.days !== undefined && !after && <span data-edge="" className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize" />}
      </Parts.Event>
    </div>
  )
})

const dayLines = DAYS.map((day, i) => <i key={day} className="absolute inset-y-0 border-l border-line" style={{ left: pct(i, 7) }} />)

export function WeekGrid({ events, onChange }: { events: Events; onChange: (events: Events) => void }) {
  const { pieces, bars, rows } = useMemo(() => layoutWeek(events), [events])
  const scroller = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    scroller.current!.scrollTop = 6.5 * 54
  }, [])
  return (
    <Parts.Root events={events} onEventsChange={onChange} className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-line pr-3 pl-13">
        <div className="grid grid-cols-7">
          {DAYS.map((day, i) => (
            <div key={day} className="flex h-10 items-center gap-1.5 px-2.5 text-mute">
              <b className={i === 2 ? "grid size-6.5 place-items-center rounded-full bg-accent text-white" : "text-[15px] text-ink"}>
                {21 + i}
              </b>
              {day}
            </div>
          ))}
        </div>
        <div role="group" aria-label="Ganztägig" className="relative" style={{ height: rows * ROW + 6 }}>
          {dayLines}
          {bars.map((bar) => (
            <BarCard key={bar.ev.id} {...bar} />
          ))}
        </div>
      </div>
      <div ref={scroller} data-scroll="" className="min-h-0 flex-1 overflow-y-scroll" tabIndex={0} role="region" aria-label="Woche">
        <div className="flex h-[1296px]">
          <div className="relative w-13 shrink-0 text-[11.5px] text-mute">
            {Array.from({ length: 23 }, (_, i) => (
              <span key={i} className="absolute right-2 -translate-y-1/2" style={{ top: pct(i + 1, 24) }}>
                {i + 1}:00
              </span>
            ))}
          </div>
          <Parts.Surface className="hours relative flex-1">
            {dayLines}
            {pieces.map(({ key, ...piece }) => (
              <PieceCard key={key} id={key} {...piece} />
            ))}
            <Parts.Tail className="pointer-events-none absolute top-0 z-10 hidden rounded-b-[7px] shadow-xl data-[hue=fam]:bg-fam data-[hue=ms]:bg-ms data-[hue=priv]:bg-priv data-[hue=work]:bg-work" />
          </Parts.Surface>
        </div>
      </div>
    </Parts.Root>
  )
}
