import { createParts } from "@ui-sdk/react/primitive"
import { type MouseEvent, useLayoutEffect, useMemo, useRef, useState } from "react"
import { addDays, clock, dayOf } from "../dates"
import { format, formatTime, t } from "../i18n"
import { isBar, type Items } from "./item"
import { labelOf } from "./label"
import { Marks } from "./Marks"
import { isPlainClick } from "./press"
import { layoutMonth, limitRows } from "./layout"
import { monthGrid } from "./month-grid"

const Parts = createParts(monthGrid, { root: "div", cell: "div", span: "div", event: "button" })
const ROW = 22
const HEAD = 30

type Props = {
  from: string
  weeks: number
  columns: number
  /** Like "2026-12"; other months are dimmed. Empty dims none. */
  month: string
  items: Items
  now: string
  open?: string
  onMove: (id: string, days: number, copy: boolean) => void
  onOpen: (id: string) => void
  onCreate: (day: number, days: number) => void
  onDay: (day: string) => void
}

export function MonthGrid({ from, weeks, columns, month, items, now, open, onMove, onOpen, onCreate, onDay }: Props) {
  const layout = useMemo(() => layoutMonth(Object.values(items), weeks, columns), [items, weeks, columns])
  const pct = (part: number) => `${(part / columns) * 100}%`
  const template = { gridTemplateColumns: `repeat(${columns}, 1fr)` }
  const frame = useRef<HTMLDivElement>(null)
  const [height, setHeight] = useState(700)
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([entry]) => setHeight(entry.contentRect.height))
    observer.observe(frame.current!)
    return () => observer.disconnect()
  }, [])
  const rows = Math.max(1, Math.floor((height / weeks - HEAD - 2) / ROW))
  const today = dayOf(now)

  const click = (event: MouseEvent) => {
    const id = (event.target as Element).closest<HTMLElement>("[data-key]")?.dataset.key
    if (id) onOpen(id)
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="grid border-b border-line" style={template}>
        {Array.from({ length: columns }, (_, i) => (
          <span key={i} className="px-2.5 pb-2 font-medium text-mute phone:px-0 phone:text-center phone:text-xs">{format(addDays(from, i), { weekday: "short" })}</span>
        ))}
      </div>
      <div ref={frame} className="min-h-0 flex-1">
        <Parts.Root weeks={weeks} columns={columns} onMove={onMove} onRangeSelect={onCreate} onClick={click} data-cells={columns} data-weeks={weeks} className="flex h-full flex-col" role="region" aria-label={t.grid}>
          {layout.map((bars, week) => {
            const { shown, hidden } = limitRows(bars, rows, columns)
            return (
              <div key={week} className="relative grid flex-1" style={template}>
                {hidden.map((count, column) => {
                  const day = addDays(from, week * 7 + column)
                  const name = format(day, { day: "numeric", month: "long" })
                  return (
                    <Parts.Cell key={day} value={day} onClick={(event: MouseEvent) => event.target === event.currentTarget && isPlainClick(event) && onCreate(week * 7 + column, 1)} className="border-b border-l border-line first:border-l-0">
                      <button type="button" onClick={() => onDay(day)} aria-label={t.showDay(name)} aria-current={day === today ? "date" : undefined} className={`m-1 grid h-5.5 min-w-5.5 place-items-center rounded-full px-1 text-xs font-semibold ${day === today ? "bg-accent text-paper" : day.startsWith(month) ? "hover:bg-hover" : "font-normal text-mute hover:bg-hover"}`}>
                        {Number(day.slice(8))}
                      </button>
                      {count > 0 && (
                        <button type="button" onClick={() => onDay(day)} aria-label={`${t.more(count)}, ${name}`} className="absolute truncate rounded-[5px] px-1.5 text-left phone:px-0.5 text-[11.5px] font-medium text-mute hover:bg-hover" style={{ left: pct(column), width: pct(1), top: HEAD + (rows - 1) * ROW, height: ROW }}>
                          {t.more(count)}
                        </button>
                      )}
                    </Parts.Cell>
                  )
                })}
                <Parts.Span value={String(week)} className="pointer-events-none absolute inset-y-0.5 z-10 hidden rounded-[7px] border-2 border-ink/50 bg-ink/6" />
                {shown.map(({ item, first, last, before, after, row }) => {
                  const filled = isBar(item)
                  return (
                    <div key={item.id} className="absolute px-0.5 pb-0.5" style={{ left: pct(first), width: pct(last - first + 1), top: HEAD + row * ROW, height: ROW }}>
                      <Parts.Event
                        value={`${item.id}#${week}`}
                        aria-label={labelOf(item, from)}
                        data-state={item.state}
                        data-free={item.free ? "" : undefined}
                        data-done={item.done ? "" : undefined}
                        data-answer={item.answer}
                        data-key={item.id}
                        data-color={item.color}
                        data-past={item.end <= now ? "" : undefined}
                        data-open={open === item.id ? "" : undefined}
                        className={`event items-center gap-1.5 px-1.5 text-[11.5px] phone:gap-1 phone:px-0.5 phone:text-[11px] ${before ? "" : "rounded-l-[5px]"} ${after ? "" : "rounded-r-[5px]"} ${filled ? "" : "bg-paper! hover:bg-(--tint)! data-dragging:bg-(--tint)!"}`}
                      >
                        {!filled && <span className="size-1.5 shrink-0 rounded-full bg-(--tone)" />}
                        <strong className="truncate font-semibold"><Marks item={item} />{item.title || t.untitled}</strong>
                        {item.days === undefined && !before && <span className="ml-auto shrink-0 phone:hidden">{formatTime(`2000-01-01T${clock(item.startMin)}`)}</span>}
                      </Parts.Event>
                    </div>
                  )
                })}
              </div>
            )
          })}
        </Parts.Root>
      </div>
    </div>
  )
}
