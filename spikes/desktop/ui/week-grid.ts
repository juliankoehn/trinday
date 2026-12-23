import {
  announce,
  bindDrag,
  type ChangeDetails,
  createChange,
  css,
  definePrimitive,
  dragThreshold,
  live,
  selects,
} from "@ui-sdk/core"
import { DAY, type Ev, STEP, snapMove, snapResize } from "./snap"

export type Events = Record<string, Ev>
type Draft = { start: Ev; next: Ev; dayPx: number; minPx: number }
type Mode = "move" | "resize"

export type WeekGridOptions = {
  events?: Events
  defaultEvents?: Events
  onEventsChange?: (events: Events, details: ChangeDetails<"drag" | "move-key">) => void
}

const time = (min: number) => `${Math.floor(min / 60) % 24}:${String(min % 60).padStart(2, "0")}`
const idOf = (key: string) => key.split("#")[0]
const same = (a: Ev, b: Ev) => a.day === b.day && a.days === b.days && a.startMin === b.startMin && a.endMin === b.endMin

function draftStyle({ start, next, dayPx, minPx }: Draft) {
  const x = (next.day - start.day) * dayPx
  if (start.days) {
    const grow = ((next.days ?? 1) - start.days) * dayPx
    return css({ transform: `translate(${x}px, 0)`, width: grow ? `calc(100% + ${grow}px)` : undefined })
  }
  return css({
    transform: `translate(${x}px, ${(next.startMin - start.startMin) * minPx}px)`,
    height: `${(Math.min(DAY, next.endMin) - next.startMin) * minPx}px`,
  })
}

function tailStyle({ start, next, dayPx, minPx }: Draft) {
  if (start.days || next.endMin <= DAY || next.day === 6) return undefined
  return css({ display: "block", left: `${(next.day + 1) * dayPx}px`, width: `${dayPx}px`, height: `${(next.endMin - DAY) * minPx}px` })
}

export const weekGrid = definePrimitive({
  name: "week-grid",
  options: { events: "value", defaultEvents: "value", onEventsChange: "callback" },
  controlled: ["events"],
  live: ["drafts"],
  state: (options: WeekGridOptions) => ({
    events: options.events ?? options.defaultEvents ?? {},
    drafts: {} as Record<string, Draft>,
  }),
  sync: (options) => (options.events === undefined ? {} : { events: options.events }),
  api: (context) => {
    const change = createChange(context)
    let surface: HTMLElement | undefined
    let stop: (() => void) | undefined
    context.onDestroy(() => stop?.())

    const commit = (next: Ev, reason: "drag" | "move-key", event: Event) => {
      const { events } = context.store.get()
      const old = events[next.id]
      if (same(old, next)) return
      change("events", { ...events, [next.id]: next }, { reason, event })
      announce(next.days ? `${next.title}, ${next.days} Tage` : `${next.title}, ${time(next.startMin)} bis ${time(next.endMin)}`)
    }

    return {
      attach: (el: HTMLElement) => {
        surface = el
      },
      pointerdown(event: PointerEvent, id: string, el: HTMLElement, mode: Mode) {
        if (event.button !== 0 || !surface) return
        stop?.()
        const start = context.store.get().events[id]
        const box = surface.getBoundingClientRect()
        const dayPx = box.width / 7
        const minPx = box.height / 1440
        let next = start
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const dDays = Math.round((x - event.clientX) / dayPx)
            const dMin = (y - event.clientY) / minPx
            const moved = mode === "move" ? snapMove(start, dDays, dMin) : snapResize(start, dDays, dMin)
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
      keydown(event: KeyboardEvent, id: string) {
        const by = { ArrowUp: [0, -STEP], ArrowDown: [0, STEP], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[event.key]
        if (!event.altKey || !by) return
        event.preventDefault()
        const ev = context.store.get().events[id]
        commit(event.shiftKey ? snapResize(ev, by[0], by[1]) : snapMove(ev, by[0], by[1]), "move-key", event)
      },
    }
  },
  slots: (slot) => ({
    root: slot({}),
    surface: slot({ bind: (el, { api }) => api.attach(el) }),
    tail: slot({
      attrs: () => ({ "aria-hidden": "true" }),
      live: live((state) => {
        const [draft] = Object.values(state.drafts)
        return { "data-hue": draft?.next.hue, style: draft && tailStyle(draft) }
      }),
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
          style: draft && (rest ? css({ visibility: "hidden" }) : draftStyle(draft)),
        }
      }),
      on: {
        pointerdown: (event, { el, api, key }) => {
          const resize = (event.target as Element).closest("[data-edge]") !== null
          api.pointerdown(event, idOf(key), el!, resize ? "resize" : "move")
        },
        keydown: (event, { api, key }) => api.keydown(event, idOf(key)),
      },
    }),
  }),
})
