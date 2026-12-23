import { mount } from "@ui-sdk/core/testing"
import { afterEach, beforeEach, expect, test } from "vitest"
import { weekGrid } from "./week-grid"

let view: ReturnType<typeof setup>
function setup() {
  const mounted = mount(
    weekGrid,
    { defaultEvents: { a: { id: "a", day: 2, startMin: 600, endMin: 660, hue: "work", title: "A" } } },
    `<root><event value="a">A</event></root>`,
  )
  // 100 px per day, 1 px per minute
  mounted.root.getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
  return mounted
}
beforeEach(() => void (view = setup()))
afterEach(() => view.unmount())

const point = (type: string, x: number, y: number, on: EventTarget = document) =>
  on.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, isPrimary: true, bubbles: true, cancelable: true, pointerType: "mouse" }))

async function startDrag() {
  const el = view.part("event", "a")!
  point("pointerdown", 250, 610, el)
  point("pointermove", 300, 640)
  await view.settle()
  point("pointermove", 350, 670)
  await view.settle()
  expect(el.hasAttribute("data-dragging")).toBe(true)
  return el
}

test("a finished drag moves the event once", async () => {
  await startDrag()
  point("pointerup", 350, 670)
  await view.settle()
  expect(view.state.events.a).toMatchObject({ day: 3, startMin: 660, endMin: 720 })
  expect(view.changes).toHaveLength(1)
})

test("Escape puts the event back", async () => {
  const el = await startDrag()
  document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))
  await view.settle()
  expect(view.changes).toHaveLength(0)
  expect(view.state.events.a).toMatchObject({ day: 2, startMin: 600 })
  expect(el.hasAttribute("data-dragging")).toBe(false)
})

test("losing the pointer ends the drag", async () => {
  const el = await startDrag()
  point("pointercancel", 350, 670)
  await view.settle()
  expect(view.changes).toHaveLength(0)
  expect(el.hasAttribute("data-dragging")).toBe(false)
})

test("Alt with an arrow moves the focused event", async () => {
  view.part("event", "a")!.focus()
  await view.keys("Alt+ArrowDown")
  expect(view.state.events.a).toMatchObject({ startMin: 615, endMin: 675 })
})
