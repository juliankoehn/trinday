import type { MouseEvent } from "react"

/** Where the pointer went down, and whether a popup was open then: that click only closes the popup. */
let press = { x: 0, y: 0, closes: false }
window.addEventListener("pointerdown", ({ clientX: x, clientY: y }) => (press = { x, y, closes: document.querySelector("[data-editor]") !== null }), true)

/** Neither the end of a drag nor the click that closes the editor. */
export const isPlainClick = ({ clientX, clientY }: MouseEvent) => !press.closes && Math.hypot(clientX - press.x, clientY - press.y) < 5
