import { announce, bindDrag, type ChangeDetails, createChange, css, definePrimitive, dragThreshold, live, selects } from "@ui-sdk/core"
import { isTouch } from "./press"
import { convert, DAY, isBar, type Item, type Items, snapDays, snapMove, snapRange, snapResize, STEP } from "./item"

type Draft = { start: Item; next: Item; dayPx: number; minPx: number }
type Mode = "move" | "resize"
/** With `days` it covers whole days, and the minutes are 0. */
export type Range = { day: number; days?: number; startMin: number; endMin: number }

export type TimeGridOptions = {
  events?: Items
  defaultEvents?: Items
  onEventsChange?: (events: Items, details: ChangeDetails<"drag" | "move-key">) => void
  onRangeSelect?: (range: Range) => void
  /** What screen readers hear after an event moved. */
  describe?: (item: Item) => string
  columns?: number
}

const idOf = (key: string) => key.split("#")[0]
const same = (a: Item, b: Item) => a.day === b.day && a.days === b.days && a.startMin === b.startMin && a.endMin === b.endMin

/** The drag turns an all-day event into a timed one or back. The event stays pale in its place and a ghost shows the target. */
const converts = ({ start, next }: Draft) => (start.days === undefined) !== (next.days === undefined)

function ghost(draft: Draft | undefined, bars: boolean, columns: number) {
  if (!draft || !converts(draft) || (draft.next.days !== undefined) !== bars) return
  const { day, days, startMin, endMin } = draft.next
  const first = Math.max(0, day)
  const width = bars ? Math.min(columns, day + days!) - first : 1
  const place = { display: "block", left: `${(first / columns) * 100}%`, width: `${(width / columns) * 100}%` }
  return css(bars ? place : { ...place, top: `${(startMin / DAY) * 100}%`, height: `${((endMin - startMin) / DAY) * 100}%` })
}

function draftStyle(draft: Draft) {
  if (converts(draft)) return css({ opacity: "0.4" })
  const { start, next, dayPx, minPx } = draft
  const x = (next.day - start.day) * dayPx
  if (isBar(start)) {
    const grow = ((next.days ?? 0) - (start.days ?? 0)) * dayPx
    return css({ transform: `translate(${x}px, 0)`, width: grow ? `calc(100% + ${grow}px)` : undefined })
  }
  return css({
    transform: `translate(${x}px, ${(next.startMin - start.startMin) * minPx}px)`,
    height: `${(Math.min(DAY, next.endMin) - next.startMin) * minPx}px`,
  })
}

function tailStyle(draft: Draft, columns: number) {
  const { start, next, dayPx, minPx } = draft
  if (converts(draft)) return undefined
  if (isBar(start) || next.endMin <= DAY || next.day === columns - 1) return undefined
  return css({ display: "block", left: `${(next.day + 1) * dayPx}px`, width: `${dayPx}px`, height: `${(next.endMin - DAY) * minPx}px` })
}

export const timeGrid = definePrimitive({
  name: "time-grid",
  options: {
    events: "value",
    defaultEvents: "value",
    onEventsChange: "callback",
    onRangeSelect: "callback",
    describe: "callback",
    columns: "number",
  },
  controlled: ["events"],
  live: ["drafts", "range"],
  state: (options: TimeGridOptions) => ({
    events: options.events ?? options.defaultEvents ?? {},
    drafts: {} as Record<string, Draft>,
    range: undefined as Range | undefined,
    columns: options.columns ?? 7,
  }),
  sync: (options) => ({ columns: options.columns ?? 7, ...(options.events === undefined ? {} : { events: options.events }) }),
  api: (context) => {
    const change = createChange(context)
    let surface: HTMLElement | undefined
    let stop: (() => void) | undefined
    context.onDestroy(() => stop?.())

    const commit = (next: Item, reason: "drag" | "move-key", event: Event) => {
      const { events } = context.store.get()
      if (!events[next.id] || same(events[next.id], next)) return
      change("events", { ...events, [next.id]: next }, { reason, event })
      const text = context.options().describe?.(next)
      if (text && !next.fixed) announce(text)
    }

    return {
      attach: (el: HTMLElement) => {
        surface = el
      },
      grab(event: PointerEvent, id: string, el: HTMLElement, mode: Mode) {
        if (event.button !== 0 || isTouch(event) || !surface) return
        stop?.()
        const { events, columns } = context.store.get()
        const start = events[id]
        const box = surface.getBoundingClientRect()
        const [dayPx, minPx] = [box.width / columns, box.height / DAY]
        let next = start
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const dDays = Math.round((x - event.clientX) / dayPx)
            // Read again, so scrolling while dragging counts as movement.
            const dMin = (y - event.clientY + box.top - surface!.getBoundingClientRect().top) / minPx
            const edge = surface!.closest("[data-scroll]")?.getBoundingClientRect().top ?? -Infinity
            const grid = surface!.getBoundingClientRect()
            const at = { day: Math.floor((x - grid.left) / dayPx), minute: (y - grid.top) / minPx }
            const converted = mode === "move" ? convert(start, columns, dDays, y < edge ? "bars" : "grid", at) : undefined
            const moved = converted ?? (mode === "move" ? snapMove(start, columns, dDays, dMin) : snapResize(start, dDays, dMin))
            if (same(moved, next) && context.store.get().drafts[id]) return
            next = moved
            context.store.set({ drafts: { [id]: { start, next, dayPx, minPx } } })
          },
          onEnd: (last, canceled) => {
            context.store.set({ drafts: {} })
            if (!canceled) commit(next, "drag", last)
          },
        })
      },
      /** Within one day it selects a time, across several whole days. Above the hours it is always whole days. */
      select(event: PointerEvent, el: HTMLElement, bars = false) {
        if (event.button !== 0 || isTouch(event) || event.target !== el) return
        stop?.()
        const { columns } = context.store.get()
        const minuteAt = (y: number) => {
          const box = el.getBoundingClientRect()
          return ((y - box.top) / box.height) * DAY
        }
        const box = el.getBoundingClientRect()
        const columnAt = (x: number) => ((x - box.left) / box.width) * columns
        const from = minuteAt(event.clientY)
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const { day, days } = snapDays(columnAt(event.clientX), columnAt(x), columns)
            context.store.set({ range: bars || days > 1 ? { day, days, startMin: 0, endMin: 0 } : { day, ...snapRange(from, minuteAt(y)) } })
          },
          onEnd: (_, canceled) => {
            const { range } = context.store.get()
            context.store.set({ range: undefined })
            if (!canceled && range) context.options().onRangeSelect?.(range)
          },
        })
      },
      keydown(event: KeyboardEvent, id: string) {
        const by = { ArrowUp: [0, -STEP], ArrowDown: [0, STEP], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[event.key]
        if (!event.altKey || !by) return
        event.preventDefault()
        const { events, columns } = context.store.get()
        const item = events[id]
        commit(event.shiftKey ? snapResize(item, by[0], by[1]) : snapMove(item, columns, by[0], by[1]), "move-key", event)
      },
    }
  },
  slots: (slot) => ({
    root: slot({}),
    surface: slot({
      bind: (el, { api }) => api.attach(el),
      on: { pointerdown: (event, { el, api }) => api.select(event, el!) },
    }),
    /** The row of whole days above the hours. */
    days: slot({ on: { pointerdown: (event, { el, api }) => api.select(event, el!, true) } }),
    /** The rest of a dragged event on the next day. */
    tail: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live((state) => {
        const [draft] = Object.values(state.drafts)
        return { "data-color": draft?.next.color, style: draft && tailStyle(draft, state.columns) }
      }),
    }),
    bar: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live(({ drafts, columns }) => {
        const [draft] = Object.values(drafts)
        return { "data-color": draft?.next.color, style: ghost(draft, true, columns) }
      }),
    }),
    card: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live(({ drafts, columns }) => {
        const [draft] = Object.values(drafts)
        return { "data-color": draft?.next.color, style: ghost(draft, false, columns) }
      }),
    }),
    range: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live(({ range, columns }) => ({
        style: range && css({
          display: "block",
          left: `${(range.day / columns) * 100}%`,
          width: `${((range.days ?? 1) / columns) * 100}%`,
          top: `${(range.startMin / DAY) * 100}%`,
          height: range.days ? "100%" : `${((range.endMin - range.startMin) / DAY) * 100}%`,
        }),
      })),
    }),
    /** Where the selected whole days will lie. */
    span: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live(({ range, columns }) => ({
        style: range?.days ? css({ display: "block", left: `${(range.day / columns) * 100}%`, width: `${(range.days / columns) * 100}%` }) : undefined,
      })),
    }),
    event: slot<{ value: string }>({
      props: { value: "string" },
      selects: selects({ events: ({ key }) => [idOf(key)], drafts: ({ key }) => [idOf(key)] }),
      attrs: () => ({ type: "button" }),
      live: live((state, { key }) => {
        const draft = state.drafts[idOf(key)]
        const rest = key !== idOf(key)
        return {
          "data-dragging": draft ? "" : undefined,
          style: draft && (rest && !converts(draft) ? css({ visibility: "hidden" }) : draftStyle(draft)),
        }
      }),
      on: {
        pointerdown: (event, { el, api, key }) => {
          const resize = (event.target as Element).closest("[data-edge]") !== null
          api.grab(event, idOf(key), el!, resize ? "resize" : "move")
        },
        keydown: (event, { api, key }) => api.keydown(event, idOf(key)),
      },
    }),
  }),
})
