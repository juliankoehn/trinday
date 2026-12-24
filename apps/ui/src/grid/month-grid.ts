import { bindDrag, css, definePrimitive, dragThreshold, live, selects } from "@ui-sdk/core"
import { isCopy, isTouch } from "./press"

export type MonthGridOptions = {
  weeks?: number
  /** Shown days of each week. */
  columns?: number
  /** An event was moved by whole days. */
  onMove?: (id: string, days: number, copy: boolean) => void
}

const idOf = (key: string) => key.split("#")[0]

export const monthGrid = definePrimitive({
  name: "month-grid",
  options: { weeks: "number", columns: "number", onMove: "callback" },
  live: ["drafts"],
  state: (options: MonthGridOptions) => ({ weeks: options.weeks ?? 5, columns: options.columns ?? 7, drafts: {} as Record<string, { x: number; y: number }> }),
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
