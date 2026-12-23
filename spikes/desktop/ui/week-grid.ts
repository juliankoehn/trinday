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
import { type Ev, STEP, snapMove, snapResize } from "./snap"

export type Events = Record<string, Ev>
type Draft = { x: number; y: number; grow: number }
type Mode = "move" | "resize"

export type WeekGridOptions = {
  events?: Events
  defaultEvents?: Events
  onEventsChange?: (events: Events, details: ChangeDetails<"drag" | "move-key">) => void
}

const time = (min: number) => `${Math.floor(min / 60)}:${String(min % 60).padStart(2, "0")}`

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
    let root: HTMLElement | undefined
    let stop: (() => void) | undefined
    context.onDestroy(() => stop?.())

    const commit = (next: Ev, reason: "drag" | "move-key", event: Event) => {
      const { events } = context.store.get()
      const old = events[next.id]
      if (old.day === next.day && old.startMin === next.startMin && old.endMin === next.endMin) return
      change("events", { ...events, [next.id]: next }, { reason, event })
      announce(`${next.title}, ${time(next.startMin)} bis ${time(next.endMin)}`)
    }

    return {
      attach: (el: HTMLElement) => {
        root = el
      },
      pointerdown(event: PointerEvent, id: string, el: HTMLElement, mode: Mode) {
        if (event.button !== 0 || !root) return
        stop?.()
        const start = context.store.get().events[id]
        const box = root.getBoundingClientRect()
        const dayPx = box.width / 7
        const minPx = box.height / 1440
        let next = start
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const dMin = (y - event.clientY) / minPx
            const moved =
              mode === "move"
                ? snapMove(start, Math.round((x - event.clientX) / dayPx), dMin)
                : snapResize(start, dMin)
            const same = moved.day === next.day && moved.startMin === next.startMin && moved.endMin === next.endMin
            next = moved
            if (same && context.store.get().drafts[id]) return
            context.store.set({
              drafts: {
                [id]: {
                  x: (moved.day - start.day) * dayPx,
                  y: (moved.startMin - start.startMin) * minPx,
                  grow: mode === "resize" ? (moved.endMin - start.endMin) * minPx : 0,
                },
              },
            })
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
        commit(event.shiftKey ? snapResize(ev, by[1]) : snapMove(ev, by[0], by[1]), "move-key", event)
      },
    }
  },
  slots: (slot) => ({
    root: slot({ bind: (el, { api }) => api.attach(el) }),
    event: slot<{ value: string }>({
      props: { value: "string" },
      selects: selects({ events: ({ key }) => [key], drafts: ({ key }) => [key] }),
      attrs: () => ({ type: "button" }),
      live: live((state, { key }) => {
        const draft = state.drafts[key]
        return {
          "data-dragging": draft ? "" : undefined,
          style:
            draft &&
            css({
              transform: `translate(${draft.x}px, ${draft.y}px)`,
              height: draft.grow ? `calc(100% + ${draft.grow}px)` : undefined,
            }),
        }
      }),
      on: {
        pointerdown: (event, { el, api, key }) => {
          const resize = (event.target as Element).closest("[data-edge]") !== null
          api.pointerdown(event, key, el!, resize ? "resize" : "move")
        },
        keydown: (event, { api, key }) => api.keydown(event, key),
      },
    }),
  }),
})
