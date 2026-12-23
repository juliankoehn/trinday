import { beforeEach, expect, test, vi } from "vitest"
import { Store } from "../src/store"
import { A, B, event, FakeApi, FakeDisk, HOME, SPORT } from "./fake-api"

let api: FakeApi
let store: Store
let disk: FakeDisk
const settled = () => vi.waitFor(() => expect(store.get()).toMatchObject({ status: "ready", waiting: 0 }))

beforeEach(async () => {
  disk = new FakeDisk()
  api = new FakeApi()
  store = new Store(api, disk, 5)
  await store.refresh()
})

test("an action shows at once and is saved", async () => {
  store.run({ events: { upsert: [event(A)] } })
  expect(store.get().events.has(A)).toBe(true)
  await settled()
  expect(api.events.get(A)?.version).toBe(1)
})

test("quick edits of the same event do not get in each other's way", async () => {
  for (const title of ["1", "2", "3"]) store.run({ events: { upsert: [event(A, { title })] } })
  await settled()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)).toMatchObject({ title: "3", version: 3 })
})

test("undo reverses creating, changing and deleting", async () => {
  store.run({ events: { upsert: [event(A, { title: "old" })] } })
  store.run({ events: { upsert: [event(A, { title: "new" })] } })
  store.run({ events: { delete: [A] } })
  store.undo()
  expect(store.get().events.get(A)?.title).toBe("new")
  store.undo()
  expect(store.get().events.get(A)?.title).toBe("old")
  store.undo()
  await settled()
  expect(api.events.size).toBe(0)
  expect(store.undo()).toBe(false)
})

test("undo brings a deleted calendar back with its events", async () => {
  store.run({ calendars: { upsert: [{ id: SPORT, name: "Sport", color: "green", visible: true, version: 0 }] } })
  store.run({ events: { upsert: [event(A, { calendarId: SPORT })] } })
  await settled()
  store.run({ calendars: { delete: [SPORT] } })
  expect(store.get().events.size).toBe(0)
  await settled()
  store.undo()
  await settled()
  expect([api.calendars.size, api.events.size]).toEqual([2, 1])
})

test("without a server nothing is lost and it is sent later", async () => {
  api.fail = "unavailable"
  store.run({ events: { upsert: [event(A)] } })
  await vi.waitFor(() => expect(store.get().status).toBe("offline"))
  expect(store.get()).toMatchObject({ waiting: 1 })
  expect(store.get().events.has(A)).toBe(true)
  api.fail = undefined
  await settled()
  expect(api.events.has(A)).toBe(true)
})

test("a lost answer does not apply an action twice", async () => {
  api.loseAnswer = true
  store.run({ events: { upsert: [event(A)] } })
  await settled()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)?.version).toBe(1)
})

const title = (text: string) => ({ events: { upsert: [event(A, { ...store.get().events.get(A), title: text })] } })
const theirs = (over: object) => api.events.set(A, { ...api.events.get(A)!, ...over, version: 9 })
const idle = () => vi.waitFor(() => expect(store.get()).toMatchObject({ status: "ready", waiting: 0 }))

test("different fields changed in two places both stay", async () => {
  store.run(title("old"))
  await idle()
  theirs({ notes: "from elsewhere" })
  store.run(title("mine"))
  await idle()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)).toMatchObject({ title: "mine", notes: "from elsewhere" })
  store.undo()
  await idle()
  expect(api.events.get(A)).toMatchObject({ title: "old", notes: "from elsewhere" })
})

test.each([["mine", "mine 2"], ["theirs", "elsewhere"]] as const)("the same field asks once, and %s settles it", async (choice, expected) => {
  store.run(title("old"))
  await idle()
  api.fail = "unavailable"
  store.run(title("mine 1"))
  store.run(title("mine 2"))
  theirs({ title: "elsewhere" })
  api.fail = undefined
  await store.refresh()
  await vi.waitFor(() => expect(store.get().issues).toHaveLength(1))
  expect(api.events.get(A)?.title).toBe("elsewhere")
  expect(store.get().events.get(A)?.title).toBe("mine 2")
  // Whatever does not depend on it goes on.
  store.run({ events: { upsert: [event(B)] } })
  await vi.waitFor(() => expect(api.events.has(B)).toBe(true))
  store.resolve(store.get().issues[0].id, choice)
  await idle()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)?.title).toBe(expected)
})

test("undo does not take back what another window changed since", async () => {
  store.run(title("old"))
  store.run(title("mine"))
  await idle()
  theirs({ title: "elsewhere" })
  await store.refresh()
  expect(store.undo()).toBe(false)
  expect(api.events.get(A)?.title).toBe("elsewhere")
})

test("an event changed here and deleted elsewhere can be kept", async () => {
  store.run(title("old"))
  await idle()
  api.events.delete(A)
  store.run(title("mine"))
  await vi.waitFor(() => expect(store.get().issues).toHaveLength(1))
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect(api.events.get(A)?.title).toBe("mine")
})

test("an event made for a calendar that is gone is offered in another one", async () => {
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "green", visible: true, version: 1 })
  await store.refresh()
  api.calendars.delete(SPORT)
  store.run({ events: { upsert: [event(A, { calendarId: SPORT })] } })
  await vi.waitFor(() => expect(store.get().issues).toHaveLength(1))
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect(api.events.get(A)?.calendarId).toBe(HOME)
})

test("deleting a calendar asks when it holds an event nobody here has seen", async () => {
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "green", visible: true, version: 1 })
  await store.refresh()
  api.events.set(B, event(B, { calendarId: SPORT, version: 1 }))
  store.run({ calendars: { delete: [SPORT] } })
  await vi.waitFor(() => expect(store.get().issues).toHaveLength(1))
  expect(api.events.has(B)).toBe(true)
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect([api.calendars.has(SPORT), api.events.has(B)]).toEqual([false, false])
})

test("a refused action stays until the user drops it, with what builds on it", async () => {
  api.refuse = true
  store.run({ events: { upsert: [event(A)] } })
  store.run(title("next"))
  await vi.waitFor(() => expect(store.get().issues).toMatchObject([{ issue: "refused" }]))
  expect(store.get().events.has(A)).toBe(true)
  store.resolve(store.get().issues[0].id, "theirs")
  await idle()
  expect(store.get()).toMatchObject({ issues: [], waiting: 0 })
  expect(store.get().events.has(A)).toBe(false)
})

test("everything survives a restart without a server", async () => {
  store.run(title("saved"))
  await idle()
  api.fail = "unavailable"
  store.run(title("offline"))
  store.run({ events: { upsert: [event(B)] } })
  await vi.waitFor(() => expect(disk.saved?.queue).toHaveLength(2))
  const next = new Store(api, disk, 5)
  void next.refresh()
  await vi.waitFor(() => expect(next.get()).toMatchObject({ status: "offline", waiting: 2 }))
  expect(next.get().events.get(A)?.title).toBe("offline")
  api.fail = undefined
  await vi.waitFor(() => expect(next.get()).toMatchObject({ status: "ready", waiting: 0 }))
  expect(api.events.get(A)?.title).toBe("offline")
  expect(api.events.has(B)).toBe(true)
})

test("a lost answer before a restart is not asked about", async () => {
  api.loseAnswer = true
  store.run({ events: { upsert: [event(A)] } })
  await vi.waitFor(() => expect(api.events.has(A)).toBe(true))
  const next = new Store(api, disk, 5)
  await next.refresh()
  expect(next.get()).toMatchObject({ waiting: 0, issues: [] })
  expect(api.events.get(A)?.version).toBe(1)
})

test("changes of another account wait until it is back or the user drops them", async () => {
  api.fail = "unavailable"
  store.run({ events: { upsert: [event(A)] } })
  await vi.waitFor(() => expect(disk.saved?.queue).toHaveLength(1))
  const other = new FakeApi()
  other.workspace = "other"
  const next = new Store(other, disk, 5)
  await next.refresh()
  expect(next.get().status).toBe("otherAccount")
  other.workspace = "ws"
  await next.refresh()
  expect([...other.events.keys()]).toEqual([A])

  const third = new FakeApi()
  third.workspace = "third"
  other.fail = "unauthenticated"
  next.run({ events: { upsert: [event(B)] } })
  await vi.waitFor(() => expect(next.get().status).toBe("signedOut"))
  await vi.waitFor(() => expect(disk.saved?.queue).toHaveLength(1))
  const last = new Store(third, disk, 5)
  await last.refresh()
  last.discard()
  await vi.waitFor(() => expect(last.get().status).toBe("ready"))
  expect([last.get().events.size, third.requests.length]).toEqual([0, 0])
})

test("the app says when changes cannot be kept", async () => {
  disk.broken = true
  api.fail = "unavailable"
  store.run({ events: { upsert: [event(A)] } })
  await vi.waitFor(() => expect(store.get().atRisk).toBe(true))
})

test("an edit after a lost answer still counts as based on it", async () => {
  api.loseAnswer = true
  store.run({ events: { upsert: [event(A, { title: "1" })] } })
  store.run({ events: { upsert: [event(A, { title: "2" })] } })
  await settled()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)).toMatchObject({ title: "2", version: 2 })
})

test("a refresh during a save happens afterwards", async () => {
  store.run({ events: { upsert: [event(A)] } })
  api.events.set(B, event(B, { version: 1 }))
  void store.refresh()
  await vi.waitFor(() => expect(store.get().events.has(B)).toBe(true))
})

const conflicted = () => vi.waitFor(() => expect(store.get().issues).toHaveLength(1))
const offline = async () => {
  api.fail = "unavailable"
  store.run({ events: { upsert: [event("00000000-0000-4000-8000-0000000000ff")] } })
  await vi.waitFor(() => expect(store.get().status).toBe("offline"))
}
const online = () => {
  api.fail = undefined
  return store.refresh()
}
const series = (rule: string) => event(A, { ...store.get().events.get(A), rule })

test("the same split of a series in two places asks instead of doubling the dates", async () => {
  store.run({ events: { upsert: [event(A, { rule: "FREQ=DAILY" })] } })
  await idle()
  theirs({ rule: "FREQ=DAILY;COUNT=2" })
  api.events.set(SPORT, event(SPORT, { title: "their tail", version: 1 }))
  store.run({ events: { upsert: [series("FREQ=DAILY;COUNT=2"), event(B, { title: "my tail" })] } })
  await conflicted()
  await store.refresh()
  expect(store.get().issues).toHaveLength(1)
  expect(api.events.has(B)).toBe(false)
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect([store.get().issues.length, api.events.has(B)]).toEqual([0, true])
})

test("a split whose answer was lost is not asked about", async () => {
  store.run({ events: { upsert: [event(A, { rule: "FREQ=DAILY" })] } })
  await idle()
  api.loseAnswer = true
  store.run({ events: { upsert: [series("FREQ=DAILY;COUNT=2"), event(B)] } })
  await idle()
  expect([store.get().issues.length, api.events.get(B)?.version]).toEqual([0, 1])
})

test("taking the other version drops everything that was built on the own one", async () => {
  store.run({ events: { upsert: [event(A, { title: "old", rule: "FREQ=DAILY" })] } })
  await idle()
  await offline()
  store.run(title("mine"))
  store.run({ events: { upsert: [series("FREQ=DAILY;COUNT=2"), event(B)] } })
  store.run({ events: { upsert: [event(B, { title: "tail" })] } })
  theirs({ title: "elsewhere" })
  await online()
  await conflicted()
  store.resolve(store.get().issues[0].id, "theirs")
  await idle()
  expect(store.get().issues).toEqual([])
  expect(store.get().events.has(B)).toBe(false)
  expect(api.events.get(A)).toMatchObject({ title: "elsewhere", rule: "FREQ=DAILY" })
})

test("taking the other version does not silently cancel deleting its calendar", async () => {
  api.calendars.set(SPORT, { id: SPORT, name: "Sport", color: "green", visible: true, version: 1 })
  await store.refresh()
  store.run({ events: { upsert: [event(A, { title: "old", calendarId: SPORT })] } })
  await idle()
  await offline()
  store.run(title("mine"))
  store.run({ calendars: { delete: [SPORT] } })
  theirs({ title: "elsewhere" })
  await online()
  await vi.waitFor(() => expect(store.get().issues.length).toBeGreaterThan(0))
  store.resolve(store.get().issues[0].id, "theirs")
  await conflicted()
  expect(api.calendars.has(SPORT)).toBe(true)
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect([api.calendars.has(SPORT), api.events.has(A)]).toEqual([false, false])
})

test("an edit undone before it was sent leaves nothing to decide", async () => {
  store.run(title("old"))
  await idle()
  await offline()
  store.run(title("mine"))
  store.undo()
  theirs({ title: "elsewhere" })
  await online()
  await idle()
  expect(store.get().issues).toEqual([])
  expect(api.events.get(A)?.title).toBe("elsewhere")
})

test("an edit undone after its first attempt failed leaves nothing to decide, even after a restart", async () => {
  store.run(title("old"))
  await idle()
  api.fail = "unavailable"
  store.run(title("mine"))
  await vi.waitFor(() => expect(store.get().status).toBe("offline"))
  store.undo()
  theirs({ title: "elsewhere" })
  const count = disk.saved?.queue.length
  await vi.waitFor(() => expect(disk.saved?.queue.length).toBe(count))
  api.fail = undefined
  const next = new Store(api, disk, 5)
  await next.refresh()
  expect(next.get().issues).toEqual([])
  expect(api.events.get(A)?.title).toBe("elsewhere")
})

test("undoing an edit whose answer was lost takes it back", async () => {
  store.run(title("old"))
  await idle()
  api.loseAnswer = true
  store.run(title("mine"))
  await vi.waitFor(() => expect(api.events.get(A)?.title).toBe("mine"))
  store.undo()
  await vi.waitFor(() => expect(api.events.get(A)?.title).toBe("old"))
  expect(store.get().issues).toEqual([])
})

test("undo after keeping the own version brings the other one back", async () => {
  store.run(title("old"))
  await idle()
  theirs({ title: "elsewhere" })
  store.run(title("mine"))
  await conflicted()
  store.resolve(store.get().issues[0].id, "mine")
  await idle()
  expect(api.events.get(A)?.title).toBe("mine")
  store.undo()
  await idle()
  expect(api.events.get(A)?.title).toBe("elsewhere")
})

test("an undo offer never takes back another action", async () => {
  store.run({ events: { upsert: [event(B, { title: "first" })] } })
  store.run(title("old"))
  await idle()
  const offer = store.run(title("mine"))
  await idle()
  theirs({ title: "elsewhere" })
  await store.refresh()
  expect(store.undo(offer)).toBe(false)
  expect(store.get().events.get(B)?.title).toBe("first")
})

test("after an outage an edit does not keep changes from elsewhere hidden", async () => {
  await offline()
  api.events.set(B, event(B, { version: 1 }))
  api.fail = undefined
  store.run(title("mine"))
  await vi.waitFor(() => expect(store.get().status).toBe("ready"))
  await idle()
  expect(store.get().events.has(B)).toBe(true)
})

test("a dispute that would not survive closing the window is reported", async () => {
  disk.broken = true
  store.run(title("old"))
  await idle()
  theirs({ title: "elsewhere" })
  store.run(title("mine"))
  await conflicted()
  await vi.waitFor(() => expect(store.get().atRisk).toBe(true))
})

test("what someone else saves appears at once", async () => {
  api.events.set(A, event(A, { title: "from elsewhere", version: 1 }))
  api.announce(B)
  await vi.waitFor(() => expect(store.get().events.get(A)?.title).toBe("from elsewhere"))
})

test("the echo of an own change loads nothing, a gap in the messages does", async () => {
  const before = api.loads
  store.run({ events: { upsert: [event(A)] } })
  await settled()
  expect(api.loads).toBe(before)
  api.announce()
  await vi.waitFor(() => expect(api.loads).toBe(before + 1))
})

test("a closed store listens only after the next refresh", async () => {
  await settled()
  const before = api.loads
  store.close()
  api.announce(B)
  await new Promise((resolve) => setTimeout(resolve, 20))
  expect(api.loads).toBe(before)
  await store.refresh()
  api.events.set(A, event(A, { version: 1 }))
  api.announce(B)
  await vi.waitFor(() => expect(store.get().events.has(A)).toBe(true))
})

test("without the server, another person never sees what is on the device", async () => {
  api.user = "a"
  api.events.set(A, event(A, { version: 1 }))
  await store.signedIn()
  await vi.waitFor(() => expect(disk.saved?.account).toBe("a"))
  const other = new FakeApi()
  Object.assign(other, { user: "b", workspace: "other", fail: "unavailable" })
  const next = new Store(other, disk, 5)
  const seen: number[] = []
  next.subscribe(() => seen.push(next.get().events.size))
  await next.refresh()
  expect([next.get().status, Math.max(...seen)]).toEqual(["offline", 0])
  await vi.waitFor(() => expect(disk.saved).toBeUndefined())
  next.close()
})

test("a sign-in as someone else counts even while the store is up to date", async () => {
  await store.refresh()
  Object.assign(api, { user: "b", workspace: "other" })
  api.events.set(B, event(B, { version: 1 }))
  await store.signedIn()
  expect([store.get().status, store.get().owner, store.get().events.has(B)]).toEqual(["ready", 1, true])
})

test("dropped data is gone from the device even while the server is away", async () => {
  api.fail = "unavailable"
  store.run({ events: { upsert: [event(A)] } })
  await vi.waitFor(() => expect(disk.saved?.queue).toHaveLength(1))
  store.discard()
  await vi.waitFor(() => expect(disk.saved).toBeUndefined())
})
