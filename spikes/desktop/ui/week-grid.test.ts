import { mount } from "@ui-sdk/core/testing"
import { afterEach, beforeEach, expect, test } from "vitest"
import { weekGrid } from "./week-grid"

let view: ReturnType<typeof setup>
function setup() {
  const mounted = mount(
    weekGrid,
    {
      defaultEvents: {
        a: { id: "a", day: 2, startMin: 600, endMin: 660, hue: "work", title: "A" },
        t: { id: "t", day: 1, days: 3, startMin: 0, endMin: 0, hue: "fam", title: "T" },
      },
    },
    `<root><event value="t">T</event><surface><event value="a">A</event><tail></tail></surface></root>`,
  )
  // 100 px per day, 1 px per minute
  mounted.part("surface")!.getBoundingClientRect = () => new DOMRect(0, 0, 700, 1440)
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

test("dragging past midnight shows the rest on the next day", async () => {
  const el = view.part("event", "a")!
  const tail = view.part("tail")!
  point("pointerdown", 250, 610, el)
  point("pointermove", 250, 800)
  await view.settle()
  point("pointermove", 250, 1420)
  await view.settle()
  expect(tail.style.height).toBe("30px")
  expect(tail.style.left).toBe("300px")
  expect(el.style.height).toBe("30px")
  point("pointerup", 250, 1420)
  await view.settle()
  expect(view.state.events.a).toMatchObject({ day: 2, startMin: 1410, endMin: 1470 })
  expect(tail.style.height).toBe("")
})

test("an all-day event moves by whole days", async () => {
  const el = view.part("event", "t")!
  point("pointerdown", 150, 10, el)
  point("pointermove", 200, 60)
  await view.settle()
  point("pointermove", 360, 300)
  await view.settle()
  point("pointerup", 360, 300)
  await view.settle()
  expect(view.state.events.t).toMatchObject({ day: 3, days: 3, startMin: 0 })
})

test("Alt, Shift and an arrow make an all-day event longer", async () => {
  view.part("event", "t")!.focus()
  await view.keys("Alt+Shift+ArrowRight")
  expect(view.state.events.t).toMatchObject({ day: 1, days: 4 })
})
