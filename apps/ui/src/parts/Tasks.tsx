import { bindDrag, dragThreshold } from "@ui-sdk/core"
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox"
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover"
import { type FormEvent, type PointerEvent, useMemo, useState } from "react"
import type { Calendar } from "../api"
import type { CalendarEvent } from "../core"
import { dayOf } from "../dates"
import { type Slot, slotAt } from "../grid/press"
import { format, formatTime, t } from "../i18n"
import { type Group, groupTasks, type TaskEvent } from "../tasks"
import { inView } from "../zones"
import { Choice, Swatch } from "./Choice"
import { DateField } from "./DateField"
import { Icon } from "./icons"

const LENGTHS = [15, 30, 45, 60, 90, 120, 180, 240, 480]
const row = "grid grid-cols-[72px_1fr] items-center gap-2"

export function DueField({ due, today, onChange }: { due: string | null; today: string; onChange: (due: string | null) => void }) {
  if (!due) return <button type="button" onClick={() => onChange(today)} className="field text-mute">{t.addDue}</button>
  return (
    <span className="flex gap-1">
      <DateField label={t.due} value={due} onChange={onChange} />
      <button type="button" aria-label={t.removeDue} title={t.removeDue} onClick={() => onChange(null)} className="icon-button text-mute"><Icon name="close" /></button>
    </span>
  )
}

function TaskForm({ event, calendars, today, onSave, onDelete }: { event: TaskEvent; calendars: Calendar[]; today: string; onSave: (event: TaskEvent) => void; onDelete: () => void }) {
  const [draft, setDraft] = useState(event)
  const { task } = draft
  const set = (part: Partial<TaskEvent>) => setDraft({ ...draft, ...part })
  function submit(submitted: FormEvent) {
    submitted.preventDefault()
    onSave(draft)
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-2.5">
      <PopoverTitle className="sr-only">{t.editTask}</PopoverTitle>
      <input aria-label={t.eventTitle} placeholder={t.addTitle} value={draft.title} maxLength={1000} onChange={(change) => set({ title: change.target.value })} className="-mx-1 h-8 rounded-[7px] px-1 text-[15px] font-semibold outline-0" />
      <div className={row}><span className="text-mute">{t.due}</span><DueField due={task.due} today={today} onChange={(due) => set({ task: { ...task, due } })} /></div>
      {/* On the calendar the length is that of the event. */}
      {!task.planned && (
        <div className={row}>
          <span className="text-mute">{t.length}</span>
          <Choice label={t.length} value={String(task.minutes)} items={[...new Set([...LENGTHS, task.minutes])].sort((a, b) => a - b).map((minutes) => ({ value: String(minutes), label: t.duration(minutes) }))} onChange={(minutes) => set({ task: { ...task, minutes: Number(minutes) } })} />
        </div>
      )}
      <div className={row}>
        <span className="text-mute">{t.calendar}</span>
        <Choice label={t.calendar} value={draft.calendarId} items={calendars.map((calendar) => ({ value: calendar.id, label: calendar.name, mark: <Swatch color={calendar.color} /> }))} onChange={(calendarId) => set({ calendarId })} />
      </div>
      <textarea aria-label={t.notes} placeholder={t.notes} value={draft.notes} rows={3} maxLength={20_000} onChange={(change) => set({ notes: change.target.value })} className="field h-auto resize-none py-1.5" />
      <div className="flex justify-end">
        <button type="button" onClick={onDelete} className="button mr-auto -ml-2 px-2 text-danger"><Icon name="trash" /> {t.delete}</button>
        <button type="submit" className="button primary">{t.save}</button>
      </div>
    </form>
  )
}

type Props = {
  events: CalendarEvent[]
  calendars: ReadonlyMap<string, Calendar>
  now: string
  onAdd: (line: string) => void
  onSave: (event: TaskEvent) => void
  onDone: (event: TaskEvent, done: boolean) => void
  onDelete: (event: TaskEvent) => void
  onPlan: (event: TaskEvent, slot: Slot) => void
  onClose: () => void
}

export function Tasks({ events, calendars, now, onAdd, onSave, onDone, onDelete, onPlan, onClose }: Props) {
  const today = dayOf(now)
  const groups = useMemo(() => groupTasks(events, today), [events, today])
  const [line, setLine] = useState("")
  const [open, setOpen] = useState<string>()
  const [showDone, setShowDone] = useState(false)
  const [drag, setDrag] = useState<{ event: TaskEvent; x: number; y: number; slot?: Slot }>()
  const empty = Object.values(groups).every((list) => list.length === 0)

  function grab(down: PointerEvent<HTMLElement>, event: TaskEvent) {
    if (down.button !== 0) return
    bindDrag(down.currentTarget, down.nativeEvent, {
      threshold: dragThreshold,
      cancelOnEscape: true,
      onMove: ({ x, y }) => setDrag({ event, x, y, slot: slotAt(x, y, event.task.minutes) }),
      onEnd: (last, canceled) => {
        setDrag(undefined)
        const slot = slotAt(last.clientX, last.clientY, event.task.minutes)
        if (!canceled && slot) onPlan(event, slot)
      },
    })
  }
  const about = (event: TaskEvent) => {
    const { task } = event
    const short = (day: string) => (day === today ? t.today : format(day, { weekday: "short", day: "numeric", month: "short" }))
    const { kind, start } = inView(event.when)
    if (task.planned) return `${short(dayOf(start))}${kind === "timed" ? `, ${formatTime(start)}` : ""} · ${t.duration(task.minutes)}`
    return [task.due && t.dueOn(short(task.due)), t.duration(task.minutes)].filter(Boolean).join(" · ")
  }
  const section = (name: Group) => {
    const list = name === "done" ? groups.done.slice(-50).toReversed() : groups[name]
    if (!list.length || (name === "done" && !showDone)) return null
    return (
      <section key={name} aria-label={t.taskGroups[name]}>
        {name !== "done" && <h3 className={`px-1.5 pb-1 text-xs font-medium ${name === "overdue" ? "text-danger" : "text-mute"}`}>{t.taskGroups[name]}</h3>}
        <ul>
          {list.map((event) => (
            <li key={event.id} data-color={event.color ?? calendars.get(event.calendarId)?.color ?? "gray"} className="flex items-start gap-1 rounded-[7px] hover:bg-hover">
              <Checkbox aria-label={t.markDone(event.title || t.untitled)} checked={event.task.done} onCheckedChange={(done) => onDone(event, done === true)} className="mt-1 ml-0.5 grid size-6 shrink-0 cursor-pointer place-items-center rounded-full">
                <span className="grid size-4 place-items-center rounded-full border-[1.6px] border-(--tone) text-(--tone) [&_svg]:size-3"><CheckboxIndicator><Icon name="check" /></CheckboxIndicator></span>
              </Checkbox>
              <Popover open={open === event.id} onOpenChange={(next) => setOpen(next ? event.id : undefined)}>
                <PopoverTrigger onPointerDown={(down: PointerEvent<HTMLElement>) => grab(down, event)} className={`min-w-0 flex-1 touch-none rounded-[7px] py-1.5 pr-2 pl-0.5 text-left ${drag?.event.id === event.id ? "opacity-40" : ""}`}>
                  <span className={`line-clamp-2 font-medium wrap-anywhere ${event.task.done ? "text-mute line-through" : ""}`}>{event.title || t.untitled}</span>
                  {!event.task.done && <span className="flex items-center gap-1 text-xs text-mute [&_svg]:size-3">{event.task.planned && <Icon name="calendar" />}{about(event)}</span>}
                </PopoverTrigger>
                <PopoverContent side="left" align="start" sideOffset={10} collisionPadding={12} className="popup w-80 p-4">
                  <TaskForm
                    event={event} calendars={[...calendars.values()]} today={today}
                    onSave={(next) => {
                      setOpen(undefined)
                      onSave(next)
                    }}
                    onDelete={() => {
                      setOpen(undefined)
                      onDelete(event)
                    }}
                  />
                </PopoverContent>
              </Popover>
            </li>
          ))}
        </ul>
      </section>
    )
  }

  return (
    <aside aria-label={t.tasks} className="flex w-70 shrink-0 flex-col border-l border-line bg-side max-[1100px]:absolute max-[1100px]:inset-y-0 max-[1100px]:right-0 max-[1100px]:z-10 max-[1100px]:shadow-pop">
      <div className="flex items-center py-3 pr-2 pl-5">
        <h2 className="flex-1 text-[15px] font-semibold">{t.tasks}</h2>
        <button type="button" aria-label={t.closeTasks} onClick={onClose} className="icon-button"><Icon name="close" /></button>
      </div>
      <form
        className="px-3.5 pb-3"
        onSubmit={(event) => {
          event.preventDefault()
          if (line.trim()) onAdd(line)
          setLine("")
        }}
      >
        <input aria-label={t.addTask} placeholder={t.addTaskHint} value={line} maxLength={1000} onChange={(event) => setLine(event.target.value)} className="h-8.5 w-full rounded-[7px] border border-line bg-paper px-2.5 focus-visible:border-ink focus-visible:outline-0" />
      </form>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-3.5 pb-4">
        {empty && <p className="px-1.5 leading-relaxed text-mute">{t.noTasks}</p>}
        {(["overdue", "today", "later", "someday"] as const).map(section)}
        {groups.done.length > 0 && <button type="button" aria-expanded={showDone} onClick={() => setShowDone(!showDone)} className="button self-start px-1.5 font-medium text-mute">{t.doneTasks(groups.done.length)}</button>}
        {section("done")}
      </div>
      {drag && (
        <div
          aria-hidden="true" data-color={drag.event.color ?? calendars.get(drag.event.calendarId)?.color ?? "gray"}
          className="pointer-events-none fixed z-50 overflow-hidden rounded-[7px] bg-(--tint) px-2 py-1 text-xs font-semibold text-(--tone) shadow-xl outline-2 -outline-offset-2 outline-(--tone)"
          style={drag.slot ? { left: drag.slot.box.x, top: drag.slot.box.y, width: drag.slot.box.width, height: drag.slot.box.height } : { left: drag.x + 8, top: drag.y + 8, width: 180 }}
        >
          <span className="block truncate">{drag.event.title || t.untitled}</span>
        </div>
      )}
    </aside>
  )
}
