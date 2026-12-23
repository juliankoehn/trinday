import { beforeEach, expect, test, vi } from "vitest"
import { Store } from "../src/store"
import { event, FakeApi } from "./fake-api"

let api: FakeApi
let store: Store
const refused = vi.fn()
const settled = () => vi.waitFor(() => expect(store.get()).toMatchObject({ status: "ready", waiting: 0 }))

beforeEach(async () => {
  refused.mockClear()
  api = new FakeApi()
  store = new Store(api, refused, 5)
  await store.refresh()
})

test("an action shows at once and is saved", async () => {
  store.run({ events: { upsert: [event("a")] } })
  expect(store.get().events.has("a")).toBe(true)
  await settled()
  expect(api.events.get("a")?.version).toBe(1)
})

test("quick edits of the same event do not get in each other's way", async () => {
  for (const title of ["1", "2", "3"]) store.run({ events: { upsert: [event("a", { title })] } })
  await settled()
  expect(refused).not.toHaveBeenCalled()
  expect(api.events.get("a")).toMatchObject({ title: "3", version: 3 })
})

test("undo reverses creating, changing and deleting", async () => {
  store.run({ events: { upsert: [event("a", { title: "old" })] } })
  store.run({ events: { upsert: [event("a", { title: "new" })] } })
  store.run({ events: { delete: ["a"] } })
  store.undo()
  expect(store.get().events.get("a")?.title).toBe("new")
  store.undo()
  expect(store.get().events.get("a")?.title).toBe("old")
  store.undo()
  await settled()
  expect(api.events.size).toBe(0)
  expect(store.undo()).toBe(false)
})

test("undo brings a deleted calendar back with its events", async () => {
  store.run({ calendars: { upsert: [{ id: "sport", name: "Sport", color: "green", visible: true, version: 0 }] } })
  store.run({ events: { upsert: [event("a", { calendarId: "sport" })] } })
  await settled()
  store.run({ calendars: { delete: ["sport"] } })
  expect(store.get().events.size).toBe(0)
  await settled()
  store.undo()
  await settled()
  expect([api.calendars.size, api.events.size]).toEqual([2, 1])
})

test("without a server nothing is lost and it is sent later", async () => {
  api.fail = "unavailable"
  store.run({ events: { upsert: [event("a")] } })
  await vi.waitFor(() => expect(store.get().status).toBe("offline"))
  expect(store.get()).toMatchObject({ waiting: 1 })
  expect(store.get().events.has("a")).toBe(true)
  api.fail = undefined
  await settled()
  expect(api.events.has("a")).toBe(true)
})

test("a lost answer does not apply an action twice", async () => {
  api.loseAnswer = true
  store.run({ events: { upsert: [event("a")] } })
  await settled()
  expect(refused).not.toHaveBeenCalled()
  expect(api.events.get("a")?.version).toBe(1)
})

test("a change made elsewhere wins and the user hears about it", async () => {
  store.run({ events: { upsert: [event("a")] } })
  await settled()
  api.events.set("a", event("a", { title: "elsewhere", version: 7 }))
  store.run({ events: { upsert: [event("a", { title: "mine" })] } })
  await settled()
  expect(refused).toHaveBeenCalledWith("stale")
  expect(store.get().events.get("a")?.title).toBe("elsewhere")
})

const foreign = async () => {
  store.run({ events: { upsert: [event("a", { title: "first" })] } })
  await settled()
  store.run({ events: { upsert: [event("a", { title: "mine" })] } })
  await settled()
  api.events.set("a", event("a", { title: "elsewhere", version: 9 }))
}
test("undo does not overwrite what another window changed since", async () => {
  await foreign()
  await store.refresh()
  store.undo()
  await settled()
  expect(refused).toHaveBeenCalledWith("stale")
  expect(api.events.get("a")?.title).toBe("elsewhere")
})

test("edits that waited for the server do not overwrite newer ones", async () => {
  await foreign()
  api.fail = "unavailable"
  store.run({ events: { upsert: [event("a", { title: "waiting 1" })] } })
  store.run({ events: { upsert: [event("a", { title: "waiting 2" })] } })
  await vi.waitFor(() => expect(store.get().status).toBe("offline"))
  api.fail = undefined
  await settled()
  expect(refused).toHaveBeenCalledTimes(1)
  expect(api.events.get("a")?.title).toBe("elsewhere")
  expect(store.get().events.get("a")?.title).toBe("elsewhere")
})

test("an edit after a lost answer still counts as based on it", async () => {
  api.loseAnswer = true
  store.run({ events: { upsert: [event("a", { title: "1" })] } })
  store.run({ events: { upsert: [event("a", { title: "2" })] } })
  await settled()
  expect(refused).not.toHaveBeenCalled()
  expect(api.events.get("a")).toMatchObject({ title: "2", version: 2 })
})

test("a refresh during a save happens afterwards", async () => {
  store.run({ events: { upsert: [event("a")] } })
  api.events.set("b", event("b", { version: 1 }))
  void store.refresh()
  await vi.waitFor(() => expect(store.get().events.has("b")).toBe(true))
})
