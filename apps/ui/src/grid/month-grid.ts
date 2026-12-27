import { bindDrag, css, definePrimitive, dragThreshold, live, selects } from "@ui-sdk/core"
import { isCopy, isTouch } from "./press"

export type MonthGridOptions = {
  weeks?: number
  /** Shown days of each week. */
  columns?: number
  /** An event was moved by whole days. */
  onMove?: (id: string, days: number, copy: boolean) => void
  /** Several days were selected, counted from the first one on screen. */
  onRangeSelect?: (day: number, days: number) => void
}

const idOf = (key: string) => key.split("#")[0]

export const monthGrid = definePrimitive({
  name: "month-grid",
  options: { weeks: "number", columns: "number", onMove: "callback", onRangeSelect: "callback" },
  live: ["drafts", "range"],
  state: (options: MonthGridOptions) => ({ weeks: options.weeks ?? 5, columns: options.columns ?? 7, drafts: {} as Record<string, { x: number; y: number }>, range: undefined as { first: number; last: number } | undefined }),
  sync: (options) => ({ weeks: options.weeks ?? 5, columns: options.columns ?? 7 }),
  api: (context) => {
    let surface: HTMLElement | undefined
    let stop: (() => void) | undefined
    context.onDestroy(() => stop?.())
    return {
      attach: (el: HTMLElement) => {
        surface = el
      },
      grab(event: PointerEvent, key: string, el: HTMLElement) {
        if (event.button !== 0 || isTouch(event) || !surface) return
        stop?.()
        const box = surface.getBoundingClientRect()
        const [width, height] = [box.width / context.store.get().columns, box.height / context.store.get().weeks]
        let days = 0
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const columns = Math.round((x - event.clientX) / width)
            const weeks = Math.round((y - event.clientY) / height)
            days = columns + weeks * 7
            context.store.set({ drafts: { [key]: { x: columns * width, y: weeks * height } } })
          },
          onEnd: (last, canceled) => {
            context.store.set({ drafts: {} })
            if (!canceled && days) context.options().onMove?.(idOf(key), days, isCopy(last))
          },
        })
      },
      select(event: PointerEvent, el: HTMLElement) {
        if (event.button !== 0 || isTouch(event) || event.target !== el || !surface) return
        stop?.()
        const { columns, weeks } = context.store.get()
        const box = surface.getBoundingClientRect()
        const at = (part: number, of: number) => Math.min(of - 1, Math.max(0, Math.floor(part * of)))
        const dayAt = ({ clientX, clientY }: { clientX: number; clientY: number }) => at((clientY - box.top) / box.height, weeks) * 7 + at((clientX - box.left) / box.width, columns)
        const start = dayAt(event)
        stop = bindDrag(el, event, {
          threshold: dragThreshold,
          cancelOnEscape: true,
          onMove: ({ x, y }) => {
            const day = dayAt({ clientX: x, clientY: y })
            context.store.set({ range: { first: Math.min(start, day), last: Math.max(start, day) } })
          },
          onEnd: (_, canceled) => {
            const { range } = context.store.get()
            context.store.set({ range: undefined })
            if (!canceled && range) context.options().onRangeSelect?.(range.first, range.last - range.first + 1)
          },
        })
      },
      keydown(event: KeyboardEvent, key: string) {
        const days = { ArrowUp: -7, ArrowDown: 7, ArrowLeft: -1, ArrowRight: 1 }[event.key]
        if (!event.altKey || !days) return
        event.preventDefault()
        context.options().onMove?.(idOf(key), days, false)
      },
    }
  },
  slots: (slot) => ({
    root: slot({ bind: (el, { api }) => api.attach(el) }),
    /** Its value is the day, so that each one is an element of its own. */
    cell: slot<{ value: string }>({ props: { value: "string" }, on: { pointerdown: (event, { el, api }) => api.select(event, el!) } }),
    /** The selected days in one week, which is its value. */
    span: slot<{ value: string }>({
      props: { value: "string" },
      attrs: () => ({ "aria-hidden": "true" }),
      live: live(({ range, columns }, { key }) => {
        const first = Math.max(0, (range?.first ?? 0) - Number(key) * 7)
        const last = Math.min(columns - 1, (range?.last ?? -1) - Number(key) * 7)
        return { style: range && first <= last ? css({ display: "block", left: `${(first / columns) * 100}%`, width: `${((last - first + 1) / columns) * 100}%` }) : undefined }
      }),
    }),
    event: slot<{ value: string }>({
      props: { value: "string" },
      selects: selects({ drafts: ({ key }) => [key] }),
      attrs: () => ({ type: "button" }),
      live: live((state, { key }) => {
        const draft = state.drafts[key]
        return { "data-dragging": draft ? "" : undefined, style: draft && css({ transform: `translate(${draft.x}px, ${draft.y}px)` }) }
      }),
      on: {
        pointerdown: (event, { el, api, key }) => api.grab(event, key, el!),
        keydown: (event, { api, key }) => api.keydown(event, key),
      },
    }),
  }),
})
