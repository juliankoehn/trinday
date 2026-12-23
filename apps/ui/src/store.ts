import { type Api, ApiError, type Calendar, type ChangeRequest, type Snapshot } from "./api"
import { type CalendarEvent, mergeEvent } from "./core"
import type { Disk } from "./disk"

/** One user action. */
export type Change = {
  calendars?: { upsert?: Calendar[]; delete?: string[] }
  events?: { upsert?: CalendarEvent[]; delete?: string[] }
}
export type Data = { calendars: ReadonlyMap<string, Calendar>; events: ReadonlyMap<string, CalendarEvent> }

/** What an action does to one item; `null` means it does not exist. `theirs` and `merged` are set while both sides disagree. */
export type ItemEdit<T> = { base: T | null; mine: T | null; theirs?: T | null; merged?: T | null }
type Edits<T> = ReadonlyMap<string, ItemEdit<T>>
export type Step = {
  id: string
  calendars: Edits<Calendar>
  events: Edits<CalendarEvent>
  /** The user has to decide before it, and what builds on it, can be sent. */
  issue?: "conflict" | "refused"
}
export type State = Data & {
  status: "loading" | "ready" | "offline"
  /** Actions the server has not confirmed yet, without those in `issues`. */
  waiting: number
  /** Events those actions touch. */
  waitingEvents: ReadonlySet<string>
  issues: Step[]
  canUndo: boolean
  /** False when waiting actions would not survive closing the window. */
  kept: boolean
}

const UNDO_STEPS = 50
const MAX_RETRY_MS = 30_000
const EMPTY: Data = { calendars: new Map(), events: new Map() }

const byId = <T extends { id: string }>(items: T[]) => new Map(items.map((item) => [item.id, item]))
const result = <T>({ mine, merged }: ItemEdit<T>) => (merged === undefined ? mine : merged)

export function sameEvent(a?: CalendarEvent | null, b?: CalendarEvent | null) {
  return a && b ? JSON.stringify({ ...a, version: 0 }) === JSON.stringify({ ...b, version: 0 }) : !a && !b
}
const sameCalendar = (a: Calendar | null, b: Calendar | null) => (a && b ? a.name === b.name && a.color === b.color && a.visible === b.visible : a === b)

function toStep(data: Data, { calendars, events }: Change): Step {
  const edits = <T extends { id: string }>(known: ReadonlyMap<string, T>, upsert: T[] = [], gone: string[] = []): Edits<T> =>
    new Map([...gone.map((id) => [id, null] as const), ...upsert.map((item) => [item.id, item] as const)].map(([id, mine]) => [id, { base: known.get(id) ?? null, mine }]))
  const lost = [...data.events.values()].filter((event) => calendars?.delete?.includes(event.calendarId)).map((event) => event.id)
  return {
    id: crypto.randomUUID(),
    calendars: edits(data.calendars, calendars?.upsert, calendars?.delete),
    events: edits(data.events, events?.upsert, [...lost, ...(events?.delete ?? [])]),
  }
}

function inverse(step: Step): Step {
  const turn = <T>(edits: Edits<T>): Edits<T> => new Map([...edits].map(([id, edit]) => [id, { base: result(edit), mine: edit.base }]))
  return { id: crypto.randomUUID(), calendars: turn(step.calendars), events: turn(step.events) }
}

type Draft = { calendars: Map<string, Calendar>; events: Map<string, CalendarEvent> }
const draftOf = (data: Data): Draft => ({ calendars: new Map(data.calendars), events: new Map(data.events) })

function apply(draft: Draft, step: Step) {
  const write = <T>(items: Map<string, T>, edits: Edits<T>) => {
    for (const [id, edit] of edits) {
      const item = result(edit)
      if (item) items.set(id, item)
      else items.delete(id)
    }
  }
  write(draft.calendars, step.calendars)
  write(draft.events, step.events)
}

/** Moves an action onto what exists now. Returns nothing when there is nothing left to do. */
function rebase(step: Step, data: Data): Step | undefined {
  const calendars = new Map<string, ItemEdit<Calendar>>()
  for (const [id, { base, mine }] of step.calendars) {
    const theirs = data.calendars.get(id) ?? null
    if (base && mine && !theirs) continue
    const pick = <K extends "name" | "color" | "visible">(name: K) => (theirs && base && mine![name] === base[name] ? theirs[name] : mine![name])
    const next = mine && { ...mine, name: pick("name"), color: pick("color"), visible: pick("visible") }
    if (!sameCalendar(next, theirs)) calendars.set(id, { base: theirs, mine: next })
  }

  const all = new Map(step.events)
  for (const event of data.events.values()) {
    // The user has never seen these, so deleting the calendar has to ask.
    if (calendars.get(event.calendarId)?.mine === null && !all.has(event.id)) all.set(event.id, { base: null, mine: null })
  }
  const exists = (id: string) => (calendars.has(id) ? calendars.get(id)!.mine !== null : data.calendars.has(id))
  const events = new Map<string, ItemEdit<CalendarEvent>>()
  let conflict = false
  for (const [id, { base, mine }] of all) {
    const theirs = data.events.get(id) ?? null
    let merged = sameEvent(base, theirs) ? { event: mine, conflict: false } : mergeEvent(base, mine, theirs)
    if (merged.event && !exists(merged.event.calendarId)) {
      const home = theirs && exists(theirs.calendarId) ? theirs.calendarId : [...data.calendars.keys()].find(exists)
      if (home) merged = { event: { ...merged.event, calendarId: home }, conflict: true }
    }
    if (merged.conflict) {
      conflict = true
      events.set(id, { base, mine, theirs, merged: merged.event })
    } else if (!sameEvent(merged.event, theirs)) events.set(id, { base: theirs, mine: merged.event })
  }

  if (!calendars.size && !events.size) return
  if (conflict) return { id: step.id, calendars, events, issue: "conflict" }
  const next: Step = { id: step.id, calendars, events }
  // The server applies an id only once, so another content needs another id.
  if (JSON.stringify(request(next)) === JSON.stringify(request(step))) return { ...next, issue: step.issue === "refused" ? "refused" : undefined }
  return { ...next, id: crypto.randomUUID() }
}

function request({ id, calendars, events }: Step): ChangeRequest {
  const batch = <T extends { id: string; version: number }>(edits: Edits<T>) => {
    const all = [...edits].map(([id, { base, mine }]) => ({ id, version: base?.version ?? 0, mine }))
    return {
      upsert: all.flatMap(({ mine, version }) => (mine ? [{ ...mine, version }] : [])),
      delete: all.flatMap(({ id, mine, version }) => (mine ? [] : [{ id, version }])),
    }
  }
  return { id, calendars: batch(calendars), events: batch(events) }
}

/** Everything a step writes, and the calendars its events need. */
const touches = (step: Step) => new Set([...step.calendars.keys(), ...step.events.keys(), ...[...step.events.values()].flatMap((edit) => result(edit)?.calendarId ?? [])])
const writes = (step: Step) => [...step.calendars.keys(), ...step.events.keys()]

/** Shows every action at once, keeps it on disk and sends it when the server is there. */
export class Store {
  #api: Api
  #disk?: Disk
  #retryMs: number
  #failures = 0
  #workspace?: string
  /** The session of this run was checked; before that nothing may be sent. */
  #signedIn = false
  #loaded = false
  #server = EMPTY
  #queue: Step[] = []
  #undo: Step[] = []
  #busy = false
  #reload = false
  #staleId?: string
  #timer?: ReturnType<typeof setTimeout>
  #kept = true
  #saving?: Promise<void>
  #dirty = false
  #listeners = new Set<() => void>()
  #state: State = { ...EMPTY, status: "loading", waiting: 0, waitingEvents: new Set(), issues: [], canUndo: false, kept: true }

  constructor(api: Api, disk?: Disk, retryMs = 3000) {
    this.#api = api
    this.#disk = disk
    this.#retryMs = retryMs
  }

  get = () => this.#state
  subscribe = (listener: () => void) => {
    this.#listeners.add(listener)
    return () => void this.#listeners.delete(listener)
  }

  run(change: Change) {
    const step = toStep(this.#state, change)
    this.#undo = [...this.#undo, inverse(step)].slice(-UNDO_STEPS)
    this.#enqueue(step)
  }

  undo = () => {
    const step = this.#undo.pop()
    if (step) this.#enqueue(step)
    return step !== undefined
  }

  /** Also picks up what another window changed. */
  refresh = () => this.#work(true)

  /** Settles an issue: `mine` keeps or retries the user's action, `theirs` drops it. */
  resolve(id: string, choice: "mine" | "theirs") {
    const at = this.#queue.findIndex((step) => step.id === id)
    const step = this.#queue[at]
    if (!step) return
    if (choice === "mine") {
      const settle = <T>(edits: Edits<T>): Edits<T> => new Map([...edits].map(([id, edit]) => [id, edit.theirs === undefined ? edit : { base: edit.theirs, mine: result(edit) }]))
      this.#queue[at] = { id: crypto.randomUUID(), calendars: settle(step.calendars), events: settle(step.events) }
    } else {
      // "Mine" was everything done to these items, and an edit of something never created is pointless.
      const gone = new Set([...step.calendars, ...step.events].filter(([, edit]) => edit.theirs !== undefined || !edit.base).map(([id]) => id))
      this.#queue = this.#queue.filter((other, i) => i !== at && !(i > at && writes(other).some((id) => gone.has(id))))
    }
    this.#rebase()
    this.#publish(this.#state.status)
    this.#save()
    void this.#work(false)
  }

  #enqueue(step: Step) {
    const next = rebase(step, this.#state)
    if (next) this.#queue.push(next)
    this.#publish(this.#state.status)
    this.#save()
    void this.#work(false)
  }

  #rebase() {
    const draft = draftOf(this.#server)
    this.#queue = this.#queue.flatMap((step) => {
      const next = rebase(step, draft)
      if (next) apply(draft, next)
      return next ?? []
    })
    // From the newest to the oldest, as they would run. What someone else changed since cannot be undone.
    const undo: Step[] = []
    for (const step of this.#undo.toReversed()) {
      const next = rebase(step, draft)
      if (!next || next.issue) continue
      apply(draft, next)
      undo.unshift(next)
    }
    this.#undo = undo
  }

  #publish(status: State["status"]) {
    const draft = draftOf(this.#server)
    for (const step of this.#queue) apply(draft, step)
    const issues = this.#queue.filter((step) => step.issue)
    this.#state = {
      ...draft,
      status,
      waiting: this.#queue.length - issues.length,
      waitingEvents: new Set(this.#queue.flatMap((step) => [...step.events.keys()])),
      issues,
      canUndo: this.#undo.length > 0,
      kept: this.#kept,
    }
    for (const listener of this.#listeners) listener()
  }

  /** One write at a time, always of the latest state. */
  #save() {
    this.#dirty = true
    this.#saving ??= this.#write().finally(() => (this.#saving = undefined))
  }
  async #write() {
    while (this.#dirty) {
      this.#dirty = false
      if (!this.#workspace) return
      const saved = { workspace: this.#workspace, ...this.#server, queue: [...this.#queue] }
      const kept = this.#disk ? await this.#disk.save(saved).then(() => true, () => false) : false
      if (kept === this.#kept) continue
      this.#kept = kept
      this.#publish(this.#state.status)
    }
  }

  async #work(reload: boolean) {
    this.#reload ||= reload
    if (this.#busy) return
    this.#busy = true
    clearTimeout(this.#timer)
    try {
      if (!this.#loaded) await this.#restore()
      if (!this.#signedIn) await this.#signIn()
      while (true) {
        const next = this.#nextStep()
        if (this.#reload) await this.#load()
        else if (next) await this.#send(next)
        else break
      }
      this.#failures = 0
      this.#publish("ready")
    } catch {
      this.#publish("offline")
      this.#timer = setTimeout(() => void this.#work(true), Math.min(this.#retryMs * 2 ** this.#failures++, MAX_RETRY_MS))
    } finally {
      this.#busy = false
    }
  }

  async #restore() {
    const saved = await this.#disk?.load().catch(() => undefined)
    this.#loaded = true
    if (!saved) return
    this.#workspace = saved.workspace
    this.#server = { calendars: saved.calendars, events: saved.events }
    this.#queue = [...saved.queue, ...this.#queue]
    this.#publish("loading")
  }

  async #signIn() {
    const { workspaceId } = await this.#api.session()
    if (this.#workspace && this.#workspace !== workspaceId) {
      this.#server = EMPTY
      this.#queue = []
      this.#undo = []
    }
    this.#workspace = workspaceId
    this.#signedIn = true
    this.#reload = true
  }

  /** The first step that does not build on one with an issue. */
  #nextStep() {
    const blocked = new Set<string>()
    for (const step of this.#queue) {
      const needs = touches(step)
      if (!step.issue && ![...needs].some((id) => blocked.has(id))) return step
      for (const id of writes(step)) blocked.add(id)
    }
  }

  async #load() {
    this.#reload = false
    const { calendars, events } = await this.#api.snapshot(this.#workspace!)
    this.#server = { calendars: byId(calendars), events: byId(events) }
    this.#rebase()
    this.#publish("ready")
    this.#save()
  }

  async #send(step: Step) {
    let saved: Snapshot
    try {
      saved = await this.#api.change(this.#workspace!, request(step))
    } catch (error) {
      const kind = error instanceof ApiError ? error.kind : "unavailable"
      if (kind === "unavailable" || kind === "unauthenticated") throw error
      // Loading the new state merges it. If that did not help, the user has to decide.
      if (kind === "stale" && this.#staleId !== step.id) this.#staleId = step.id
      else this.#queue = this.#queue.map((other) => (other.id === step.id ? { ...other, issue: "refused" } : other))
      this.#reload = true
      return
    }
    const draft = draftOf(this.#server)
    apply(draft, step)
    for (const calendar of saved.calendars) draft.calendars.set(calendar.id, calendar)
    for (const event of saved.events) draft.events.set(event.id, event)
    this.#server = draft
    this.#queue = this.#queue.filter((other) => other.id !== step.id)
    this.#rebase()
    this.#publish("ready")
    this.#save()
  }
}
