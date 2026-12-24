import { Command, CommandEmpty, CommandGroup, CommandGroupLabel, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command"
import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/react/dialog"
import { useDeferredValue, useMemo, useState } from "react"
import type { Calendar } from "../api"
import type { CalendarEvent, Occurrence } from "../core"
import { keyOf } from "../grid/item"
import { describeTime } from "../grid/label"
import { t } from "../i18n"
import { hasTime, parseQuick, type Quick, whenOfQuick } from "../quick"
import { describeRule } from "../rule"
import { fold, search, searchTasks } from "../search"
import { Swatch } from "./Choice"
import { Icon, type IconName } from "./icons"

export type Action = { id: string; label: string; icon: IconName; keys?: string; run: () => void }
type Props = {
  open: boolean
  actions: Action[]
  events: CalendarEvent[]
  calendars: ReadonlyMap<string, Calendar>
  now: string
  onClose: () => void
  onShow: (o: Occurrence) => void
  onAdd: (quick: Quick) => void
  onAddTask: (line: string) => void
  onShowTask: (id: string) => void
}

export function Palette({ open, onClose, ...props }: Props) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className="popup fixed inset-x-0 top-[14vh] z-40 phone:top-2 phone:max-h-[70dvh] mx-auto flex max-h-[64vh] w-140 max-w-[calc(100vw-2rem)] phone:max-w-[calc(100vw-1rem)] flex-col overflow-hidden">
        <DialogTitle className="sr-only">{t.palette}</DialogTitle>
        {open && <Content {...props} onClose={onClose} />}
      </DialogContent>
    </Dialog>
  )
}

const item = "flex h-9 phone:h-11 cursor-pointer items-center gap-2.5 rounded-[7px] px-2.5 data-highlighted:bg-hover"
const heading = "px-2.5 pt-2 pb-1 text-xs text-mute"

function Content({ actions, events, calendars, now, onClose, onShow, onAdd, onAddTask, onShowTask }: Omit<Props, "open">) {
  const [query, setQuery] = useState("")
  const wanted = useDeferredValue(query)
  const found = useMemo(() => search(events, wanted, now), [events, wanted, now])
  const tasks = useMemo(() => searchTasks(events, wanted), [events, wanted])
  const words = fold(query).split(/\s+/).filter(Boolean)
  const shown = actions.filter((action) => words.every((word) => fold(action.label).includes(word)))
  const quick = useMemo(() => parseQuick(query, now, [...calendars.values()].filter((one) => !one.readOnly).map((one) => one.name)), [query, now, calendars])
  const when = whenOfQuick(quick, now, "UTC")
  const calendar = quick.calendar && [...calendars.values()].find((one) => !one.readOnly && one.name === quick.calendar)
  // A line with a date that finds nothing is meant as an event. Enter must never add one when something was found.
  const first = hasTime(quick) && !found.length && !tasks.length && !shown.length
  const add = quick.title && (
    <CommandGroup key="add">
      <CommandGroupLabel className={heading}>{t.addHeading}</CommandGroupLabel>
      <CommandItem value="add-event" className={item}>
        <Icon name="plus" />
        <span className="min-w-20 flex-1 truncate font-medium">{quick.title || t.untitled}</span>
        <span className="flex min-w-0 items-center gap-2 text-mute">
          {calendar && <Swatch color={calendar.color} />}
          <span className="truncate">{[calendar && calendar.name, describeTime({ start: when.start, end: when.end, allDay: when.kind === "allDay" }), quick.rule && describeRule(quick.rule, when.start.slice(0, 10))].filter(Boolean).join(" · ")}</span>
        </span>
      </CommandItem>
      <CommandItem value="add-task" className={item}><Icon name="tasks" /><span className="flex-1">{t.addAsTask}</span></CommandItem>
    </CommandGroup>
  )
  function run(value: string) {
    const action = shown.find((action) => action.id === value)
    const event = found.find((o) => keyOf(o) === value)
    onClose()
    // Whatever opens next needs the focus this dialog gives back first.
    if (value === "add-event") return void setTimeout(() => onAdd(quick))
    if (value === "add-task") return void setTimeout(() => onAddTask(query))
    if (tasks.some((task) => task.id === value)) return void setTimeout(() => onShowTask(value))
    setTimeout(() => (action ? action.run() : event && onShow(event)))
  }
  return (
    <Command filter={false} query={query} onQueryChange={setQuery} onAction={run} className="flex min-h-0 flex-col">
      <div className="flex items-center gap-2.5 border-b border-line px-4.5">
        <Icon name="search" />
        <CommandInput aria-label={t.palette} placeholder={t.palettePlaceholder} className="h-12 min-w-0 flex-1 bg-transparent text-[15px] outline-0" />
      </div>
      <CommandEmpty className="empty:hidden p-6 text-center text-mute">{t.nothingFound}</CommandEmpty>
      <CommandList aria-label={t.palette} className="min-h-0 overflow-y-auto p-2 outline-0 empty:hidden">
        {first && add}
        {found.length > 0 && (
          <CommandGroup>
            <CommandGroupLabel className={heading}>{t.grid}</CommandGroupLabel>
            {found.map((o) => (
              <CommandItem key={keyOf(o)} value={keyOf(o)} className={item}>
                <Swatch color={calendars.get(o.calendarId)?.color ?? "gray"} />
                <span className="min-w-0 flex-1 truncate font-medium">{o.title || t.untitled}</span>
                <span className="shrink-0 text-mute">{describeTime(o)}{o.start.slice(0, 4) !== now.slice(0, 4) && ` ${o.start.slice(0, 4)}`}</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {tasks.length > 0 && (
          <CommandGroup>
            <CommandGroupLabel className={heading}>{t.tasks}</CommandGroupLabel>
            {tasks.map((task) => (
              <CommandItem key={task.id} value={task.id} className={item}>
                <Icon name="tasks" />
                <span className={`min-w-0 flex-1 truncate font-medium ${task.task!.done ? "text-mute line-through" : ""}`}>{task.title || t.untitled}</span>
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {shown.length > 0 && (
          <CommandGroup>
            <CommandGroupLabel className={heading}>{t.commands}</CommandGroupLabel>
            {shown.map((action) => (
              <CommandItem key={action.id} value={action.id} className={item}>
                <Icon name={action.icon} />
                <span className="flex-1">{action.label}</span>
                {action.keys && <kbd className="rounded-[5px] bg-side px-1.5 py-0.5 font-sans text-xs text-mute phone:hidden">{action.keys}</kbd>}
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {!first && add}
      </CommandList>
    </Command>
  )
}
