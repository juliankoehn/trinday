import { useMemo } from "react"
import { addDays, dayOf } from "../dates"
import { format, t } from "../i18n"
import { DAY, type Items } from "./item"
import { labelOf, time } from "./label"
import { Marks } from "./Marks"

type Props = { from: string; items: Items; places: ReadonlyMap<string, string>; now: string; open?: string; onOpen: (id: string) => void; onDay: (day: string) => void; onMore: () => void }

/** A list of the days that have events. What began earlier stands on the first day. */
export function Agenda({ from, items, places, now, open, onOpen, onDay, onMore }: Props) {
  const today = dayOf(now)
  const days = useMemo(() => {
    const groups = new Map<string, Items[string][]>()
    for (const item of Object.values(items)) {
      const day = addDays(from, Math.max(0, item.day))
      groups.set(day, [...(groups.get(day) ?? []), item])
    }
    for (const list of groups.values()) list.sort((a, b) => Number(b.days !== undefined) - Number(a.days !== undefined) || a.day - b.day || a.startMin - b.startMin)
    return [...groups].sort(([a], [b]) => a.localeCompare(b))
  }, [items, from])
  const when = (item: Items[string]) => {
    if (item.days === undefined) return `${time(item.startMin)} – ${item.endMin >= 2 * DAY ? format(addDays(from, item.day + Math.floor(item.endMin / DAY)), { day: "numeric", month: "short" }) : time(item.endMin)}`
    const last = addDays(from, item.day + item.days - 1)
    return item.days === 1 ? t.allDay : t.untilDate(format(last, { day: "numeric", month: "short" }))
  }

  return (
    <div data-scroll="" className="min-h-0 flex-1 overflow-y-auto border-t border-line px-6 pb-10 phone:px-3 phone:pb-24" tabIndex={0} role="region" aria-label={t.grid}>
      <div className="mx-auto max-w-190">
        {days.length === 0 && <p className="py-16 text-center text-mute">{t.noEvents}</p>}
        {days.map(([day, list]) => (
          <section key={day} aria-label={format(day, { weekday: "long", day: "numeric", month: "long" })} className="grid grid-cols-[7.5rem_1fr] gap-4 phone:grid-cols-[3rem_1fr] phone:gap-2 border-b border-line py-3 last:border-b-0">
            <button type="button" onClick={() => onDay(day)} aria-label={t.showDay(format(day, { day: "numeric", month: "long" }))} aria-current={day === today ? "date" : undefined} className="flex h-9 items-center gap-2.5 self-start rounded-[7px] px-1 text-left text-mute hover:bg-side phone:h-auto phone:flex-col phone:gap-0 phone:px-0 phone:text-center phone:text-[11px] phone:leading-tight">
              <b className={`grid size-8 shrink-0 place-items-center text-lg font-semibold ${day === today ? "rounded-full bg-accent text-on-accent" : "text-ink"}`}>{Number(day.slice(8))}</b>
              <span className={day === today ? "font-semibold text-ink" : ""}>{format(day, { weekday: "short" })}, {format(day, { month: "short" })}</span>
            </button>
            <ul className="min-w-0">
              {list.map((item) => (
                <li key={item.id}>
                  <button
                    type="button" data-key={item.id} data-color={item.color} data-state={item.state} data-open={open === item.id ? "" : undefined} aria-label={labelOf(item, from)} onClick={() => onOpen(item.id)}
                    className={`relative flex min-h-9 w-full items-center gap-3 rounded-[7px] px-2.5 text-left hover:bg-side data-open:bg-hover phone:grid phone:min-h-12 phone:grid-cols-[4px_minmax(0,1fr)] phone:gap-x-3 phone:gap-y-0 phone:py-1.5 ${item.end <= (item.days ? today : now) ? "text-mute" : ""}`}
                  >
                    <span className={`h-5 w-1 shrink-0 rounded-full phone:row-span-3 phone:h-full ${item.free || item.answer === "open" ? "border border-(--tone)" : "bg-(--tone)"}`} />
                    <span className="w-28 shrink-0 text-mute phone:order-2 phone:col-start-2 phone:w-auto">{when(item)}</span>
                    <strong className={`truncate font-medium phone:order-1 ${item.done || item.answer === "declined" ? "line-through opacity-65" : ""}`}><Marks item={item} />{item.title || t.untitled}</strong>
                    {places.get(item.id) && <span className="ml-auto max-w-[40%] truncate pl-3 text-mute phone:order-3 phone:col-start-2 phone:ml-0 phone:max-w-full phone:pl-0">{places.get(item.id)}</span>}
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ))}
        <button type="button" onClick={onMore} className="button mx-auto mt-4 bg-side">{t.moreDays}</button>
      </div>
    </div>
  )
}
