import type { MouseEvent } from "react"

/** Where the pointer went down, and whether a popup was open then: that click only closes the popup. */
let press = { x: 0, y: 0, closes: false }
window.addEventListener("pointerdown", ({ clientX: x, clientY: y }) => (press = { x, y, closes: document.querySelector("[data-editor]") !== null }), true)

/** Neither the end of a drag nor the click that closes the editor. */
export const isPlainClick = ({ clientX, clientY }: MouseEvent) => !press.closes && Math.hypot(clientX - press.x, clientY - press.y) < 5

/** A finger scrolls and swipes, so it drags nothing. */
export const isTouch = ({ pointerType }: PointerEvent) => pointerType === "touch"

/** Where the pointer is now, for keys that act on what lies under it. */
export const pointer = { x: -1, y: -1 }
window.addEventListener("pointermove", ({ clientX, clientY }) => Object.assign(pointer, { x: clientX, y: clientY }), true)

/** Dragging with Ctrl, or ⌘ on a Mac, leaves the event in place and drops a copy. */
export const isCopy = (event?: Event) => event !== undefined && !(event instanceof KeyboardEvent) && "ctrlKey" in event && (event.ctrlKey === true || (event as PointerEvent).metaKey)

export const keyAt = (x: number, y: number) => document.elementsFromPoint?.(x, y).flatMap((el) => (el as HTMLElement).dataset.key ?? [])[0]

/** The day, counted from the first one on screen, and among the hours also the minute. */
export function cellAt(x: number, y: number, only?: HTMLElement): { day: number; minute?: number } | undefined {
  for (const el of only ? [only] : document.querySelectorAll<HTMLElement>("[data-cells]")) {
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

/** A place for something `length` minutes long, with its box on screen. Among the hours it snaps to a quarter of an hour. */
export type Slot = { day: number; minute?: number; /** A day of the month grid, which says nothing about the time. */ month?: boolean; box: DOMRect }
export function slotAt(x: number, y: number, length: number): Slot | undefined {
  for (const el of document.querySelectorAll<HTMLElement>("[data-cells]")) {
    const cell = cellAt(x, y, el)
    if (!cell) continue
    const { left, top, width, height } = el.getBoundingClientRect()
    const columns = Number(el.dataset.cells)
    if (cell.minute === undefined) {
      // A grid of one row can have more than seven days.
      const column = el.dataset.weeks ? cell.day % 7 : cell.day
      const row = el.dataset.weeks ? Math.floor(cell.day / 7) : 0
      const weeks = Number(el.dataset.weeks ?? 1)
      return { day: cell.day, month: el.dataset.weeks !== undefined, box: new DOMRect(left + (column / columns) * width, top + (row / weeks) * height, width / columns, height / weeks) }
    }
    const minute = Math.min(1440 - Math.min(length, 1440), Math.floor(cell.minute / 15) * 15)
    return { day: cell.day, minute, box: new DOMRect(left + (cell.day / columns) * width, top + (minute / 1440) * height, width / columns, Math.max(20, (length / 1440) * height)) }
  }
}
