import { type Api, ApiError, type Calendar, type ChangeRequest, type Failure, type Snapshot } from "./api"
import type { CalendarEvent } from "./core"

/** One user action. The versions inside do not count, see `Base`. */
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
/** The version of each calendar and event an action was made on. */
type Base = Map<string, number>
type Step = { change: Change; base: Base }
type Queued = Step & { id: string }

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
  #undo: Step[] = []
  #busy = false
  #reload = false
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
    const undo = inverse(this.#state, change)
    const base: Base = new Map()
    for (const id of idsOf(undo)) base.set(id, this.#versionOf(id))
    this.#undo.push({ change: undo, base: new Map(base) })
    this.#enqueue({ change, base })
  }

  undo = () => {
    const step = this.#undo.pop()
    if (step) this.#enqueue(step)
    return step !== undefined
  }

  /** Also picks up what another window changed. */
  refresh = () => this.#work(true)

  /** Waiting actions on the same item share one version, and saving the first one moves them all on. */
  #versionOf(id: string) {
    for (const { base } of this.#queue) if (base.has(id)) return base.get(id)!
    return (this.#server.events.get(id) ?? this.#server.calendars.get(id))?.version ?? 0
  }

  #enqueue(step: Step) {
    this.#queue.push({ ...step, id: crypto.randomUUID() })
    this.#publish(this.#state.status)
    void this.#work(false)
  }

  #publish(status: State["status"]) {
    const data = this.#queue.reduce((data, { change }) => apply(data, change), this.#server)
    this.#state = { ...data, status, waiting: this.#queue.length, canUndo: this.#undo.length > 0 }
    for (const listener of this.#listeners) listener()
  }

  async #work(reload: boolean) {
    this.#reload ||= reload
    if (this.#busy) return
    this.#busy = true
    clearTimeout(this.#timer)
    try {
      if (!this.#workspace) {
        this.#workspace = (await this.#api.session()).workspaceId
        this.#reload = true
      }
      while (this.#reload || this.#queue.length) {
        if (this.#reload) await this.#load()
        else await this.#sendFirst()
      }
      this.#publish("ready")
    } catch {
      this.#publish("offline")
      this.#timer = setTimeout(() => void this.#work(true), this.#retryMs)
    } finally {
      this.#busy = false
    }
  }

  async #load() {
    this.#reload = false
    const { calendars, events } = await this.#api.snapshot(this.#workspace!)
    this.#server = { calendars: byId(calendars), events: byId(events) }
    this.#publish("ready")
  }

  async #sendFirst() {
    const first = this.#queue[0]
    let saved: Snapshot
    try {
      saved = await this.#api.change(this.#workspace!, request(first))
    } catch (error) {
      const kind = error instanceof ApiError ? error.kind : "unavailable"
      if (kind === "unavailable" || kind === "unauthenticated") throw error
      // It would fail again, and so would everything that builds on it.
      const independent = ({ base }: Step) => ![...base.keys()].some((id) => first.base.has(id))
      this.#queue = this.#queue.slice(1).filter(independent)
      this.#undo = this.#undo.filter(independent)
      this.#reload = true
      this.#onRefused(kind)
      return
    }
    this.#queue.shift()
    this.#server = apply(apply(this.#server, first.change), { calendars: { upsert: saved.calendars }, events: { upsert: saved.events } })
    for (const [id, version] of first.base) {
      const next = (this.#server.events.get(id) ?? this.#server.calendars.get(id))?.version ?? 0
      for (const { base } of [...this.#queue, ...this.#undo]) if (base.get(id) === version) base.set(id, next)
    }
    this.#publish("ready")
  }
}

function idsOf({ calendars, events }: Change) {
  return [...(calendars?.upsert ?? []), ...(events?.upsert ?? [])].map((item) => item.id).concat(calendars?.delete ?? [], events?.delete ?? [])
}

function request({ id, change: { calendars, events }, base }: Queued): ChangeRequest {
  const batch = <T extends { id: string; version: number }>(part?: { upsert?: T[]; delete?: string[] }) => ({
    upsert: (part?.upsert ?? []).map((item) => ({ ...item, version: base.get(item.id) ?? 0 })),
    delete: (part?.delete ?? []).map((id) => ({ id, version: base.get(id) ?? 0 })),
  })
  return { id, calendars: batch(calendars), events: batch(events) }
}
