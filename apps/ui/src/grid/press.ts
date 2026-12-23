import type { MouseEvent } from "react"

/** Where the pointer went down, and whether a popup was open then: that click only closes the popup. */
let press = { x: 0, y: 0, closes: false }
window.addEventListener("pointerdown", ({ clientX: x, clientY: y }) => (press = { x, y, closes: document.querySelector("[data-editor]") !== null }), true)

/** Neither the end of a drag nor the click that closes the editor. */
export const isPlainClick = ({ clientX, clientY }: MouseEvent) => !press.closes && Math.hypot(clientX - press.x, clientY - press.y) < 5

/** Where the pointer is now, for keys that act on what lies under it. */
export const pointer = { x: -1, y: -1 }
window.addEventListener("pointermove", ({ clientX, clientY }) => Object.assign(pointer, { x: clientX, y: clientY }), true)

/** Dragging with Ctrl leaves the event in place and drops a copy. */
export const isCopy = (event?: Event) => event !== undefined && !(event instanceof KeyboardEvent) && "ctrlKey" in event && (event.ctrlKey === true || (event as PointerEvent).metaKey)

export const keyAt = (x: number, y: number) => document.elementsFromPoint?.(x, y).flatMap((el) => (el as HTMLElement).dataset.key ?? [])[0]

/** The day, counted from the first one on screen, and among the hours also the minute. */
export function cellAt(x: number, y: number): { day: number; minute?: number } | undefined {
  for (const el of document.querySelectorAll<HTMLElement>("[data-cells]")) {
    const box = el.getBoundingClientRect()
    if (x < box.left || x >= box.right || y < box.top || y >= box.bottom) continue
    // What scrolled out of the hours lies under the header.
    const frame = el.closest("[data-scroll]")?.getBoundingClientRect()
    if (frame && (y < frame.top || y >= frame.bottom)) continue
    const day = Math.floor(((x - box.left) / box.width) * Number(el.dataset.cells))
    if (el.dataset.hours !== undefined) return { day, minute: ((y - box.top) / box.height) * 1440 }
    return { day: day + 7 * Math.floor(((y - box.top) / box.height) * Number(el.dataset.weeks ?? 1)) }
  }
}
