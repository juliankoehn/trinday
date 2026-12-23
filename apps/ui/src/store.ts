import { type Api, ApiError, type Calendar, type ChangeRequest, type Failure, type Snapshot } from "./api"
import type { CalendarEvent } from "./core"

/** One user action. Versions are added when it is sent, because an earlier action may still change them. */
export type Change = {
  calendars?: { upsert?: Calendar[]; delete?: string[] }
  events?: { upsert?: CalendarEvent[]; delete?: string[] }
}
type Data = { calendars: ReadonlyMap<string, Calendar>; events: ReadonlyMap<string, CalendarEvent> }
export type State = Data & {
  status: "loading" | "ready" | "offline"
  /** Actions the server has not confirmed yet. */
  waiting: number
  canUndo: boolean
}
type Queued = { id: string; change: Change }

const byId = <T extends { id: string }>(items: T[]) => new Map(items.map((item) => [item.id, item]))

function apply(data: Data, { calendars, events }: Change): Data {
  const nextCalendars = new Map(data.calendars)
  const nextEvents = new Map(data.events)
  for (const calendar of calendars?.upsert ?? []) nextCalendars.set(calendar.id, calendar)
  for (const id of events?.delete ?? []) nextEvents.delete(id)
  for (const event of events?.upsert ?? []) nextEvents.set(event.id, event)
  for (const id of calendars?.delete ?? []) {
    nextCalendars.delete(id)
    for (const event of nextEvents.values()) if (event.calendarId === id) nextEvents.delete(event.id)
  }
  return { calendars: nextCalendars, events: nextEvents }
}

/** The change that brings `before` back. */
function inverse(before: Data, change: Change): Change {
  const gone = new Set(change.calendars?.delete)
  const touched = [
    ...(change.events?.upsert ?? []).map((event) => event.id),
    ...(change.events?.delete ?? []),
    ...[...before.events.values()].filter((event) => gone.has(event.calendarId)).map((event) => event.id),
  ]
  const calendars = [...(change.calendars?.upsert ?? []).map((calendar) => calendar.id), ...gone]
  const split = <T>(ids: string[], known: ReadonlyMap<string, T>) => {
    const unique = [...new Set(ids)]
    return { upsert: unique.flatMap((id) => known.get(id) ?? []), delete: unique.filter((id) => !known.has(id)) }
  }
  return { calendars: split(calendars, before.calendars), events: split(touched, before.events) }
}

/** Shows every action at once and sends them one after the other. */
export class Store {
  #api: Api
  #retryMs: number
  #onRefused: (kind: Failure) => void
  #workspace?: string
  #server: Data = { calendars: new Map(), events: new Map() }
  #queue: Queued[] = []
  #undo: Change[] = []
  #busy = false
  #timer?: ReturnType<typeof setTimeout>
  #listeners = new Set<() => void>()
  #state: State = { ...this.#server, status: "loading", waiting: 0, canUndo: false }

  constructor(api: Api, onRefused: (kind: Failure) => void, retryMs = 3000) {
    this.#api = api
    this.#onRefused = onRefused
    this.#retryMs = retryMs
  }

  get = () => this.#state
  subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  run(change: Change) {
    this.#undo.push(inverse(this.#state, change))
    this.#enqueue(change)
  }

  undo = () => {
    const change = this.#undo.pop()
    if (change) this.#enqueue(change)
    return change !== undefined
  }

  /** Also picks up what another window changed. */
  refresh = () => this.#work(true)

  #enqueue(change: Change) {
    this.#queue.push({ id: crypto.randomUUID(), change })
    this.#publish(this.#state.status)
    void this.#work(false)
  }

  #publish(status: State["status"]) {
    const data = this.#queue.reduce((data, { change }) => apply(data, change), this.#server)
    this.#state = { ...data, status, waiting: this.#queue.length, canUndo: this.#undo.length > 0 }
    for (const listener of this.#listeners) listener()
  }

  async #work(reload: boolean) {
    if (this.#busy) return
    this.#busy = true
    clearTimeout(this.#timer)
    try {
      if (!this.#workspace) {
        this.#workspace = (await this.#api.session()).workspaceId
        reload = true
      }
      if (reload) await this.#load()
      while (this.#queue.length) await this.#sendFirst()
      this.#publish("ready")
    } catch {
      this.#publish("offline")
      this.#timer = setTimeout(() => void this.#work(true), this.#retryMs)
    } finally {
      this.#busy = false
    }
  }

  async #load() {
    const { calendars, events } = await this.#api.snapshot(this.#workspace!)
    this.#server = { calendars: byId(calendars), events: byId(events) }
    this.#publish("ready")
  }

  async #sendFirst() {
    const first = this.#queue[0]
    let saved: Snapshot
    try {
      saved = await this.#api.change(this.#workspace!, this.#request(first))
    } catch (error) {
      const kind = error instanceof ApiError ? error.kind : "unavailable"
      if (kind === "unavailable" || kind === "unauthenticated") throw error
      // It would fail again, so it leaves the queue and the user hears about it.
      this.#queue.shift()
      this.#undo = []
      await this.#load()
      this.#onRefused(kind)
      return
    }
    this.#queue.shift()
    this.#server = apply(apply(this.#server, first.change), { calendars: { upsert: saved.calendars }, events: { upsert: saved.events } })
    this.#publish("ready")
  }

  #request({ id, change: { calendars, events } }: Queued): ChangeRequest {
    const calendarVersion = (id: string) => this.#server.calendars.get(id)?.version ?? 0
    const eventVersion = (id: string) => this.#server.events.get(id)?.version ?? 0
    return {
      id,
      calendars: {
        upsert: (calendars?.upsert ?? []).map((calendar) => ({ ...calendar, version: calendarVersion(calendar.id) })),
        delete: (calendars?.delete ?? []).map((id) => ({ id, version: calendarVersion(id) })),
      },
      events: {
        upsert: (events?.upsert ?? []).map((event) => ({ ...event, version: eventVersion(event.id) })),
        delete: (events?.delete ?? []).map((id) => ({ id, version: eventVersion(id) })),
      },
    }
  }
}
