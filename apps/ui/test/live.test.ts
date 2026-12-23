import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { api } from "../src/api"

class FakeSource extends EventTarget {
  static all: FakeSource[] = []
  onopen?: () => void
  onmessage?: (event: { data: string }) => void
  onerror?: () => void
  closed = false
  constructor(readonly url: string) {
    super()
    FakeSource.all.push(this)
  }
  close() {
    this.closed = true
  }
}
const open = () => FakeSource.all.filter((source) => !source.closed)
let heard: (string | undefined)[]
let stop: () => void

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal("EventSource", FakeSource)
  FakeSource.all = []
  heard = []
  stop = api.watch("ws", (id) => heard.push(id))
})
afterEach(() => {
  stop()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

test("passes ids on and says when changes may have been missed", async () => {
  open()[0].onopen!()
  open()[0].onmessage!({ data: "one" })
  expect(heard).toEqual([undefined, "one"])
  open()[0].onerror!()
  await vi.advanceTimersByTimeAsync(1000)
  expect(open()).toHaveLength(1)
  open()[0].onopen!()
  expect(heard).toEqual([undefined, "one", undefined])
})

test("waits longer after each failure", async () => {
  for (const wait of [1000, 2000, 4000]) {
    open()[0].onerror!()
    await vi.advanceTimersByTimeAsync(wait - 1)
    expect(open()).toHaveLength(0)
    await vi.advanceTimersByTimeAsync(1)
    expect(open()).toHaveLength(1)
  }
})

test("a silent connection is replaced, one with signs of life is not", async () => {
  const [first] = open()
  first.onopen!()
  for (let i = 0; i < 5; i++) {
    await vi.advanceTimersByTimeAsync(20_000)
    first.dispatchEvent(new Event("ping"))
  }
  expect(open()).toEqual([first])
  await vi.advanceTimersByTimeAsync(51_000)
  expect(first.closed).toBe(true)
  expect(open()).toHaveLength(1)
})

test("stopping ends it for good", async () => {
  open()[0].onopen!()
  stop()
  await vi.advanceTimersByTimeAsync(120_000)
  expect(open()).toHaveLength(0)
  expect(heard).toEqual([undefined])
})
