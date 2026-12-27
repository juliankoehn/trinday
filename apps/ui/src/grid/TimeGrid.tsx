import { createParts } from "@ui-sdk/react/primitive"
import { type CSSProperties, memo, type MouseEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { convertTime, viewTz } from "../core"
import { addDays, dayOf, minutesOf, timeAt } from "../dates"
import { cityOf, offsetOf } from "../zones"
import { usePhone } from "../phone"
import { axisTime, format, t } from "../i18n"
import { DAY, type Item, type Items, snapRange } from "./item"
import { labelOf, time } from "./label"
import { type Bar, layoutDays, limitRows, type Piece } from "./layout"
import { isCopy, isPlainClick } from "./press"
import { Marks } from "./Marks"
import { type Range, timeGrid } from "./time-grid"

const Parts = createParts(timeGrid, { root: "div", surface: "div", event: "button", tail: "div", range: "div", bar: "div", card: "div", days: "div", span: "div" })
const ROW = 26
const pct = (part: number, of: number) => `${(part / of) * 100}%`

/** The height an event needs to be read, in pixels. */
const LEAST = 20
type Shared = { from: string; columns: number; now: string; open?: string; hour: number }
const marks = (item: Item, { from, now, open }: Shared) => ({ "aria-label": labelOf(item, from), "data-key": item.id, "data-color": item.color, "data-past": item.end <= now ? "" : undefined, "data-open": open === item.id ? "" : undefined, "data-state": item.state, "data-free": item.free ? "" : undefined, "data-done": item.done ? "" : undefined, "data-answer": item.answer })

const PieceCard = memo(function PieceCard({ id, item, day, top, to, lane, lanes, ...shared }: Omit<Piece, "key" | "from"> & { top: number } & { id: string } & Shared) {
  const rest = id !== item.id
  const height = Math.max(to - top, (LEAST / shared.hour) * 60)
  const low = (height / 60) * shared.hour < 40
  return (
    <div className="absolute p-px" style={{ left: pct(day + lane / lanes, shared.columns), width: pct(1 / lanes, shared.columns), top: pct(top, DAY), height: pct(height, DAY) }}>
      <Parts.Event
        value={id}
        {...marks(item, shared)}
        className={`event rounded-[7px] px-2 phone:px-1 phone:text-[11px] ${low ? "items-center gap-1.5" : "flex-col items-start py-1"} ${rest ? "rounded-t-none" : ""} ${item.endMin > DAY && !rest ? "rounded-b-none" : ""}`}
      >
        <strong className="max-w-full truncate font-semibold"><Marks item={item} />{item.title || t.untitled}</strong>
        <span className="whitespace-nowrap">{lanes === 1 && !low ? `${time(item.startMin)}–${time(item.endMin)}` : time(item.startMin)}</span>
        {!item.fixed && (rest || item.endMin <= DAY) && <span data-edge="" className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize" />}
      </Parts.Event>
    </div>
  )
})

const BarCard = memo(function BarCard({ item, first, last, before, after, row, ...shared }: Bar & Shared) {
  return (
    <div className="absolute p-px" style={{ left: pct(first, shared.columns), width: pct(last - first + 1, shared.columns), top: row * ROW, height: ROW }}>
      <Parts.Event value={item.id} {...marks(item, shared)} className={`event items-center gap-1.5 px-2 phone:px-1 phone:text-[11px] ${before ? "" : "rounded-l-[7px]"} ${after ? "" : "rounded-r-[7px]"}`}>
        <strong className="truncate font-semibold"><Marks item={item} />{item.title || t.untitled}</strong>
        {item.days === undefined && <span className="shrink-0">{time(item.startMin)}</span>}
        {!item.fixed && item.days !== undefined && !after && <span data-edge="" className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize" />}
      </Parts.Event>
    </div>
  )
})

type Props = {
  from: string
  columns: number
  items: Items
  now: string
  open?: string
  /** Height of an hour in pixels. */
  hour: number
  /** Other time zones to show beside the own one. */
  zones: string[]
  onZoom: (steps: number) => void
  onMove: (item: Item, copy: boolean) => void
  onOpen: (id: string) => void
  onCreate: (range: Range) => void
  onDay: (day: string) => void
}

export function TimeGrid({ from, columns, items, now, open, hour, zones, onZoom, onMove, onOpen, onCreate, onDay }: Props) {
  const { pieces, bars, rows } = useMemo(() => layoutDays(Object.values(items), columns, (LEAST / hour) * 60), [items, columns, hour])
  const [expanded, setExpanded] = useState(false)
  const collapsed = rows > 3 && !expanded
  const { shown, hidden } = collapsed ? limitRows(bars, 3, columns) : { shown: bars, hidden: [] }
  const barRows = collapsed ? 3 : rows

  const scroller = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    scroller.current!.scrollTop = 7 * hour - 12
  }, [])
  // Zooming keeps the time under the pointer, or else the middle, where it is.
  const zoomed = useRef({ hour, y: 0 })
  useLayoutEffect(() => {
    const el = scroller.current!
    const { hour: before, y } = zoomed.current
    if (before !== hour) el.scrollTop = ((el.scrollTop + (y || el.clientHeight / 2)) * hour) / before - (y || el.clientHeight / 2)
    zoomed.current = { hour, y: 0 }
  }, [hour])
  const zoom = useRef(onZoom)
  zoom.current = onZoom
  useEffect(() => {
    const el = scroller.current!
    // React listens passively, and the page itself must not zoom.
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return
      event.preventDefault()
      zoomed.current.y = event.clientY - el.getBoundingClientRect().top
      zoom.current(-event.deltaY / 100)
    }
    el.addEventListener("wheel", wheel, { passive: false })
    return () => el.removeEventListener("wheel", wheel)
  }, [])

  const today = dayOf(now)
  const days = Array.from({ length: columns }, (_, i) => addDays(from, i))
  const lines = days.map((day, i) => <i key={day} className="pointer-events-none absolute inset-y-0 border-l border-line" style={{ left: pct(i, columns) }} />)
  const shared = { from, columns, now, open, hour }
  const nowMin = minutesOf(now)
  const todayColumn = days.indexOf(today)

  // Offsets change during the year, so they hold for one day: today, or the first on screen.
  const reference = todayColumn >= 0 ? today : from
  const axis = useMemo(
    () => zones.map((zone) => ({ zone, times: Array.from({ length: 23 }, (_, i) => convertTime(timeAt(reference, (i + 1) * 60), viewTz(), zone)) })),
    [zones, reference],
  )
  const gutter = (usePhone() ? 40 : 52) * (zones.length + 1)

  const click = (event: MouseEvent) => {
    const id = (event.target as Element).closest<HTMLElement>("[data-key]")?.dataset.key
    if (id) onOpen(id)
  }
  const place = (event: MouseEvent<HTMLElement>) => {
    if (event.target !== event.currentTarget || !isPlainClick(event)) return
    const box = event.currentTarget.getBoundingClientRect()
    return { day: Math.min(columns - 1, Math.floor(((event.clientX - box.left) / box.width) * columns)), minute: ((event.clientY - box.top) / box.height) * DAY }
  }

  return (
    <Parts.Root
      events={items}
      columns={columns}
      onEventsChange={(next: Items, { event }: { event?: Event }) => {
        const moved = Object.values(next).find((item) => item !== items[item.id])
        if (moved) onMove(moved, isCopy(event))
      }}
      onRangeSelect={onCreate}
      describe={(item: Item) => labelOf(item, from)}
      onClick={click}
      className="flex min-h-0 flex-1 flex-col"
    >
      <div className="relative border-b border-line pr-3 phone:pr-0" style={{ paddingLeft: gutter }}>
        {zones.length > 0 && (
          <div className="absolute bottom-1 left-0 flex text-[11.5px] text-mute">
            {[...zones, viewTz()].map((zone) => <span key={zone} title={`${zone} (${offsetOf(zone)})`} className="w-13 phone:w-10 truncate pr-2 pl-1 text-right">{cityOf(zone)}</span>)}
          </div>
        )}
        <div className="grid" style={{ gridTemplateColumns: `repeat(${columns}, 1fr)` }}>
          {days.map((day) => (
            <button key={day} type="button" onClick={() => onDay(day)} aria-current={day === today ? "date" : undefined} aria-label={format(day, { weekday: "long", day: "numeric", month: "long" })} className="flex h-10 items-center gap-1.5 rounded-[7px] px-2.5 text-mute hover:bg-side phone:h-12 phone:flex-col-reverse phone:justify-center phone:gap-0 phone:px-0 phone:text-xs">
              <b className={day === today ? "grid size-6.5 place-items-center rounded-full bg-accent text-sm text-on-accent" : "text-[15px] font-semibold text-ink"}>{Number(day.slice(8))}</b>
              <span className={day === today ? "font-semibold text-ink" : ""}>{format(day, { weekday: columns === 1 ? "long" : "short" })}</span>
            </button>
          ))}
        </div>
        <Parts.Days
          role="group"
          aria-label={t.allDay}
          data-cells={columns}
          className="relative"
          style={{ height: Math.max(1, barRows) * ROW + 6 }}
          onClick={(event: MouseEvent<HTMLElement>) => {
            const at = place(event)
            if (at) onCreate({ day: at.day, days: 1, startMin: 0, endMin: 0 })
          }}
        >
          {lines}
          {shown.map((bar) => <BarCard key={bar.item.id} {...bar} {...shared} />)}
          <Parts.Bar className="pointer-events-none absolute top-px z-10 hidden h-6 rounded-[7px] bg-(--tint) shadow-xl outline-2 -outline-offset-2 outline-(--tone)" />
          <Parts.Span className="pointer-events-none absolute top-px z-10 hidden h-6 rounded-[7px] border-2 border-ink/50 bg-ink/6" />
          {hidden.map((count, day) => count > 0 && (
            <button key={day} type="button" onClick={() => setExpanded(true)} className="absolute h-6 truncate rounded-[7px] px-2 text-left text-xs font-medium text-mute hover:bg-hover" style={{ left: pct(day, columns), width: pct(1, columns), top: 2 * ROW }}>
              {t.more(count)}
            </button>
          ))}
          {rows > 3 && expanded && <button type="button" onClick={() => setExpanded(false)} className={`absolute right-full mr-1.5 rounded px-1 ${zones.length ? "top-1" : "bottom-1"} text-[11.5px] text-mute hover:bg-hover`}>{t.less}</button>}
        </Parts.Days>
      </div>
      <div ref={scroller} data-scroll="" className="min-h-0 flex-1 overflow-y-scroll" tabIndex={0} role="region" aria-label={t.grid}>
        <div className="flex" style={{ height: hour * 24, "--hour": `${hour}px` } as CSSProperties}>
          {axis.map(({ zone, times }) => (
            <div key={zone} data-zone={zone} className="relative w-13 shrink-0 phone:w-10 whitespace-nowrap text-[11.5px] text-mute">
              {times.map((at, i) => (
                <span key={i} title={dayOf(at) === reference ? undefined : format(dayOf(at), { weekday: "long" })} className="absolute right-2 -translate-y-1/2 phone:right-1.5" style={{ top: pct(i + 1, 24) }}>{axisTime(at)}</span>
              ))}
            </div>
          ))}
          <div className="relative w-13 shrink-0 phone:w-10 whitespace-nowrap text-[11.5px] text-mute">
            {Array.from({ length: 23 }, (_, i) => Math.abs((i + 1) * 60 - nowMin) > (16 / hour) * 60 || todayColumn < 0 ? (
              <span key={i} className="absolute right-2 -translate-y-1/2 phone:right-1.5" style={{ top: pct(i + 1, 24) }}>{axisTime(timeAt(reference, (i + 1) * 60))}</span>
            ) : null)}
            {todayColumn >= 0 && <span className="absolute right-2 -translate-y-1/2 phone:right-1.5 font-bold text-accent" style={{ top: pct(nowMin, DAY) }}>{axisTime(now, true)}</span>}
          </div>
          <Parts.Surface
            data-cells={columns}
            data-hours=""
            className="hours relative flex-1"
            onClick={(event: MouseEvent<HTMLElement>) => {
              const at = place(event)
              if (at) onCreate({ day: at.day, ...snapRange(Math.floor(at.minute / 30) * 30, Math.floor(at.minute / 30) * 30 + 60) })
            }}
          >
            {lines}
            {pieces.map(({ key, from: top, ...piece }) => <PieceCard key={key} id={key} top={top} {...piece} {...shared} />)}
            {todayColumn >= 0 && (
              <i className="pointer-events-none absolute z-5 border-t-2 border-accent before:absolute before:-top-[5px] before:-left-1 before:size-2 before:rounded-full before:bg-accent" style={{ top: pct(nowMin, DAY), left: pct(todayColumn, columns), width: pct(1, columns) }} />
            )}
            <Parts.Card className="pointer-events-none absolute z-10 hidden rounded-[7px] bg-(--tint) shadow-xl outline-2 -outline-offset-2 outline-(--tone)" />
            <Parts.Range className="pointer-events-none absolute z-10 hidden rounded-[7px] border-2 border-ink/50 bg-ink/6" />
            <Parts.Tail className="pointer-events-none absolute top-0 z-10 hidden rounded-b-[7px] bg-(--tint) shadow-xl" />
          </Parts.Surface>
        </div>
      </div>
    </Parts.Root>
  )
}
