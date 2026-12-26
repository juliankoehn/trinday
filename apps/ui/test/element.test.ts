import { beforeEach, expect, test, vi } from "vitest"

const stop = vi.fn()
const mount = vi.fn((..._: unknown[]) => stop)
vi.mock("../src/embed/mount", () => ({ mount }))
await import("../src/embed/element")

const settled = () => new Promise((done) => setTimeout(done, 10))
beforeEach(async () => {
  document.body.replaceChildren()
  await settled()
  vi.clearAllMocks()
})

test("a page that comes later is shown, and the same one again changes nothing", async () => {
  const element = document.createElement("trinday-booking")
  document.body.append(element)
  await settled()
  expect(mount).not.toHaveBeenCalled()
  element.setAttribute("page", "/ada/talk/")
  await settled()
  expect(mount.mock.calls.map(([, , page, button]) => [page, button])).toEqual([["ada/talk", undefined]])
  element.setAttribute("page", "/ada/talk/")
  await settled()
  expect([mount.mock.calls.length, stop.mock.calls.length]).toEqual([1, 0])
})

test("moving keeps what is there, and taking it out ends it", async () => {
  const element = document.createElement("trinday-booking")
  element.setAttribute("page", "ada")
  document.body.append(element)
  await settled()
  document.body.prepend(element)
  await settled()
  expect([mount.mock.calls.length, stop.mock.calls.length]).toEqual([1, 0])
  element.remove()
  await settled()
  expect(stop).toHaveBeenCalledTimes(1)
  element.setAttribute("button", "Buchen")
  document.body.append(element)
  await settled()
  expect(mount.mock.lastCall?.slice(2)).toEqual(["ada", "Buchen"])
})
