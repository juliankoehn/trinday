import { type Api, ApiError, type AssistantRequest, type BillingCommand, type BrandCommand, type Calendar, type ChangeRequest, type Connection, type ConnectionCommand, type Mirror, type SignInLeft, type Snapshot, type Login, type PlanChoice, type Right } from "./api"
import { type CalendarEvent, mergeEvent, viewTz } from "./core"
import type { Range, Where } from "./book/api"
import type { BookingCommand, Offer } from "./booking/api"
import type { Shared, TeamBookingCommand, TeamCommand } from "./booking/team"
import type { Disk } from "./disk"
import { invited } from "./guests"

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
  /** Names the user's action. It stays when merging gives the step another `id`. */
  action: string
  /** The action this one takes back. */
  undoes?: string
  calendars: Edits<Calendar>
  events: Edits<CalendarEvent>
  /** The user has to decide before it, and what builds on it, can be sent. */
  issue?: "conflict" | "refused"
}
export type State = Data & {
  connections: Connection[]
  mirrors: Mirror[]
  /** Bookings that wait for the user. Not kept on the device. */
  requests: number
  /** Where the privacy policy of this server is, by language. Known once it answered. */
  privacy: Record<string, string>
  /** Where administrators let their organisation connect calendars, by provider. */
  approvals: Record<string, string>
  /** `signedOut`: what is on the device stays usable. `otherAccount`: someone else signed in while actions still wait. `erased`: the account is gone, so this copy has to go. */
  status: "loading" | "ready" | "offline" | "signedOut" | "otherAccount" | "erased"
  /** Actions the server has not confirmed yet, without those in `issues`. */
  waiting: number
  /** Events those actions touch. */
  waitingEvents: ReadonlySet<string>
  issues: Step[]
  canUndo: boolean
  /** Some action would not survive closing the window. */
  atRisk: boolean
  /** Changes when the data belongs to someone else from now on. */
  owner: number
}

const UNDO_STEPS = 50
const MAX_RETRY_MS = 30_000
/** The server tells everyone about a change, also the window that made it. */
const REMEMBERED_IDS = 100
class OtherAccount extends Error {}
const EMPTY: Data = { calendars: new Map(), events: new Map() }

const byId = <T extends { id: string }>(items: T[]) => new Map(items.map((item) => [item.id, item]))
const result = <T>({ mine, merged }: ItemEdit<T>) => (merged === undefined ? mine : merged)

/** Events kept by an older version lack the later fields. */
const plainEvent = (event: CalendarEvent) => JSON.stringify({ color: null, free: false, private: false, guests: [], answer: null, task: null, locked: null, organizer: null, call: null, ...(event as Partial<CalendarEvent>), version: 0 })
export function sameEvent(a?: CalendarEvent | null, b?: CalendarEvent | null) {
  return a && b ? plainEvent(a) === plainEvent(b) : !a && !b
}
const OPTIONS = ["name", "color", "visible", "reminders", "allDayReminders", "sets"] as const
const sameOption = (a: Calendar, b: Calendar, name: (typeof OPTIONS)[number]) => {
  const plain = (value: unknown) => JSON.stringify(value === undefined ? (name === "sets" ? [] : null) : value)
  return plain(a[name]) === plain(b[name])
}
const sameCalendar = (a: Calendar | null, b: Calendar | null) => (a && b ? OPTIONS.every((name) => sameOption(a, b, name)) : a === b)

function toStep(data: Data, { calendars, events }: Change): Step {
  const edits = <T extends { id: string }>(known: ReadonlyMap<string, T>, upsert: T[] = [], gone: string[] = []): Edits<T> =>
    new Map([...gone.map((id) => [id, null] as const), ...upsert.map((item) => [item.id, item] as const)].map(([id, mine]) => [id, { base: known.get(id) ?? null, mine }]))
  const lost = [...data.events.values()].filter((event) => calendars?.delete?.includes(event.calendarId)).map((event) => event.id)
  return {
    id: crypto.randomUUID(),
    action: crypto.randomUUID(),
    calendars: edits(data.calendars, calendars?.upsert, calendars?.delete),
    events: edits(data.events, events?.upsert, [...lost, ...(events?.delete ?? [])]),
  }
}

function inverse(step: Step): Step {
  const turn = <T>(edits: Edits<T>): Edits<T> => new Map([...edits].map(([id, edit]) => [id, { base: result(edit), mine: edit.base }]))
  return { id: crypto.randomUUID(), action: crypto.randomUUID(), undoes: step.action, calendars: turn(step.calendars), events: turn(step.events) }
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
    // Where it comes from is not up to the user.
    const origin = theirs && { connection: theirs.connection, readOnly: theirs.readOnly, shared: theirs.shared }
    const next = mine && { ...mine, ...origin, ...Object.fromEntries(OPTIONS.flatMap((name) => (theirs && base && sameOption(mine, base, name) ? [[name, theirs[name]]] : []))) }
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
  const settled: typeof all = new Map()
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
    else if (base && !sameEvent(base, theirs)) settled.set(id, { base, mine, theirs, merged: theirs })
  }
  // Someone else split the same series there, so adding the own second part would double its dates.
  const added = [...events].filter(([, { base, mine }]) => !base && mine)
  if (settled.size && added.length) {
    conflict = true
    for (const [id, edit] of settled) events.set(id, edit)
    for (const [id, edit] of added) events.set(id, { theirs: null, merged: edit.mine, ...edit })
  }

  if (!calendars.size && !events.size) return
  const next: Step = { ...step, calendars, events, issue: undefined }
  if (conflict) return { ...next, issue: "conflict" }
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

const created = (step: Step) => [...step.calendars, ...step.events].filter(([, edit]) => !edit.base).map(([id]) => id)

/** Guests invited elsewhere since would hear about it. */
const hasGuests = (step: Step) => [...step.events.values()].some(({ base }) => base !== null && invited(base) > 0)

/** Drops edits that were taken back before the server got them. Then nobody has to decide about them either. */
function withoutUndone(queue: Step[], server: Data) {
  const undone = new Set(queue.flatMap((step) => step.undoes ?? []))
  const arrived = (step: Step) =>
    [...step.events].some(([id, edit]) => sameEvent(result(edit), server.events.get(id))) ||
    [...step.calendars].some(([id, edit]) => sameCalendar(result(edit), server.calendars.get(id) ?? null))
  const gone = new Set(queue.filter((step) => undone.has(step.action) && !arrived(step)).map((step) => step.action))
  return queue.filter((step) => !gone.has(step.action) && !(step.undoes && gone.has(step.undoes)))
}

/** Shows every action at once, keeps it on disk and sends it when the server is there. */
export class Store {
  #api: Api
  #disk?: Disk
  #retryMs: number
  #failures = 0
  #workspace?: string
  #account?: string
  /** What is here belongs to someone else than who is signed in, and must not be shown. */
  #foreign = false
  #owner = 0
  #wipe = false
  /** Counts sign-ins, so an answer for the one before is not used. */
  #session = 0
  /** The session of this run was checked; before that nothing may be sent. */
  #signedIn = false
  #loaded = false
  #server = EMPTY
  #connections: Connection[] = []
  #mirrors: Mirror[] = []
  #requests = 0
  #privacy: Record<string, string> = {}
  #approvals: Record<string, string> = {}
  #queue: Step[] = []
  #undo: Step[] = []
  #busy = false
  #reload = false
  /** The server did not know the workspace, so the session is checked once more. */
  #lost = false
  #staleId?: string
  /** The latest requests of this window. */
  #sent = new Set<string>()
  #unwatch?: () => void
  #closed = false
  #forgotten = false
  /** Actions the server may have got since the last load. */
  #attempted = new Set<string>()
  #timer?: ReturnType<typeof setTimeout>
  #kept = true
  #saving?: Promise<void>
  #dirty = false
  #listeners = new Set<() => void>()
  #state: State = { ...EMPTY, connections: [], mirrors: [], requests: 0, privacy: {}, approvals: {}, status: "loading", waiting: 0, waitingEvents: new Set(), issues: [], canUndo: false, atRisk: false, owner: 0 }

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

  /** Returns the name of the action, for `undo`. A `final` one told others about it, so nothing before it can be undone for these events. */
  run(change: Change, final = false) {
    const step = toStep(this.#state, change)
    this.#undo = final ? this.#undo.filter((other) => ![...step.events.keys()].some((id) => other.events.has(id))) : [...this.#undo, inverse(step)].slice(-UNDO_STEPS)
    this.#enqueue(step)
    return step.action
  }

  /** Takes back the latest action; with `action` only if it is that one. */
  undo(action?: string) {
    const step = this.#undo.at(-1)
    if (!step || (action && step.undoes !== action)) return false
    this.#undo.pop()
    const at = this.#queue.findIndex((other) => other.action === step.undoes)
    const own = new Set(at < 0 ? [] : writes(this.#queue[at]))
    const needed = this.#queue.slice(at + 1).some((other) => [...touches(other)].some((id) => own.has(id)))
    if (at < 0 || needed || this.#attempted.has(this.#queue[at].action)) this.#enqueue(step)
    else {
      this.#queue.splice(at, 1)
      this.#settle()
    }
    return true
  }

  /** Also picks up what another window changed. */
  refresh = () => {
    this.#closed = false
    return this.#work(true)
  }

  /** After a sign-in: it may be someone else now. */
  signedIn() {
    this.#session++
    this.#endSession()
    return this.refresh()
  }
  #endSession() {
    this.#signedIn = false
    this.#unwatch?.()
    this.#unwatch = undefined
  }

  /** Until the next `refresh`. */
  close() {
    this.#closed = true
    this.#unwatch?.()
    this.#unwatch = undefined
    clearTimeout(this.#timer)
  }

  /** Fails with an `ApiError`, so the user can correct the credentials. */
  async connect(login: Login) {
    await this.#api.connect(this.#workspace!, { ...login, tz: viewTz() })
    await this.refresh()
  }
  /** Runs a step of connecting an account at its provider. */
  async grant(step: (workspace: string, tz: string) => Promise<unknown>) {
    await step(this.#workspace!, viewTz())
    await this.refresh()
  }
  async command(connection: string, command: ConnectionCommand) {
    await this.#api.command(this.#workspace!, connection, command)
    await this.refresh()
  }
  async disconnect(connection: string, anyway = false) {
    await this.#api.disconnect(this.#workspace!, connection, anyway)
    await this.refresh()
  }
  async mirror(target: string, sources: string[], titled: string[], colors: Record<string, string>) {
    await this.#api.mirror(this.#workspace!, target, sources, titled, colors)
    await this.refresh()
  }

  included() {
    return this.#api.included(this.#workspace!)
  }
  async choosePlan(choice: PlanChoice) {
    const included = await this.#api.included(this.#workspace!, choice)
    void this.refresh()
    return included
  }
  billing(team?: string, command?: BillingCommand) {
    return this.#api.billing(this.#workspace!, team, command)
  }

  /** Everything about being booked. It stays on the server. */
  preview(offer: Offer, range: Range & Where & { minutes?: number }) {
    return this.#api.preview(this.#workspace!, offer, range)
  }
  /** How the page of the user, or of a team, looks. Without a command it only reads. */
  brand(team?: string, command?: BrandCommand) {
    return this.#api.brand(this.#workspace!, team, command)
  }
  async booking(command?: BookingCommand) {
    const setup = await this.#api.booking(this.#workspace!, command)
    if (command) void this.refresh()
    return setup
  }

  assistants() {
    return this.#api.assistants(this.#workspace!)
  }
  describeAssistant(request: AssistantRequest) {
    return this.#api.describeAssistant(this.#workspace!, request)
  }
  admitAssistant(request: AssistantRequest, rights: Right[]) {
    return this.#api.admitAssistant(this.#workspace!, request, rights)
  }
  dismissAssistant(id: string) {
    return this.#api.dismissAssistant(this.#workspace!, id)
  }

  teams() {
    return this.#api.teams(this.#workspace!)
  }
  foundTeam(name: string, own: string) {
    return this.#api.foundTeam(this.#workspace!, name, own)
  }
  team(team: string, command?: TeamCommand) {
    return this.#api.team(this.#workspace!, team, command)
  }
  takers(team: string, of: string[]) {
    return this.#api.takers(this.#workspace!, team, of)
  }
  invitation(key: string) {
    return this.#api.invitation(this.#workspace!, key)
  }
  join(key: string, name: string) {
    return this.#api.join(this.#workspace!, key, name)
  }
  async teamBooking(team: string, command?: TeamBookingCommand) {
    const setup = await this.#api.teamBooking(this.#workspace!, team, command)
    if (command) void this.refresh()
    return setup
  }
  teamPreview(team: string, shared: Shared, range: Range & Where & { minutes?: number }) {
    return this.#api.teamPreview(this.#workspace!, team, shared, range)
  }

  /** Deletes the account on the server. If that fails, everything goes on as before. */
  async erase(anyway = false): Promise<SignInLeft> {
    this.close()
    try {
      return (await this.#api.erase(this.#workspace!, anyway)).signIn
    } catch (error) {
      // It worked before, only the answer was lost.
      if (error instanceof ApiError && error.kind === "erased") return "deleted"
      void this.refresh()
      throw error
    }
  }

  /** Removes everything from this device. The store is of no use afterwards. */
  async forget() {
    this.close()
    this.#forgotten = true
    this.#dirty = false
    await this.#saving
    await this.#disk?.clear()
  }

  /** Drops what another account left here, also the actions the server never got. */
  discard() {
    this.#reset()
    void this.refresh()
  }
  #reset() {
    this.#workspace = undefined
    this.#account = undefined
    this.#foreign = false
    this.#owner++
    this.#server = EMPTY
    this.#connections = []
    this.#mirrors = []
    this.#requests = 0
    this.#queue = []
    this.#undo = []
    this.#wipe = true
    this.#save()
  }
  #leave() {
    this.#foreign = this.#queue.length > 0
    if (this.#foreign) throw new OtherAccount()
    this.#reset()
  }

  /** Settles an issue: `mine` keeps or retries the user's action, `theirs` drops it. */
  resolve(id: string, choice: "mine" | "theirs") {
    const at = this.#queue.findIndex((step) => step.id === id)
    const step = this.#queue[at]
    if (!step) return
    if (choice === "mine") {
      const settle = <T>(edits: Edits<T>): Edits<T> => new Map([...edits].map(([id, edit]) => [id, edit.theirs === undefined ? edit : { base: edit.theirs, mine: result(edit) }]))
      const kept: Step = { ...step, id: crypto.randomUUID(), issue: undefined, calendars: settle(step.calendars), events: settle(step.events) }
      this.#queue[at] = kept
      this.#undo = this.#undo.map((other) => (other.undoes === step.action ? inverse(kept) : other))
    } else {
      // "Mine" was everything done to these items, and an edit of something never created is pointless.
      const gone = new Set([...step.calendars, ...step.events].filter(([, edit]) => edit.theirs !== undefined || !edit.base).map(([id]) => id))
      const later = this.#queue.slice(at + 1).flatMap((other) => {
        if (!writes(other).some((id) => gone.has(id))) return other
        // Deleting a calendar is a decision of its own. Without its edit of the event it asks again.
        if (other.calendars.size && ![...other.calendars.keys()].some((id) => gone.has(id))) return { ...other, events: new Map([...other.events].filter(([id]) => !gone.has(id))) }
        for (const id of created(other)) gone.add(id)
        return []
      })
      this.#queue = [...this.#queue.slice(0, at), ...later]
    }
    this.#settle()
  }

  #settle() {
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
      if (!next || next.issue || (!hasGuests(step) && hasGuests(next))) continue
      apply(draft, next)
      undo.unshift(next)
    }
    this.#undo = undo
  }

  #publish(status: State["status"]) {
    if (this.#forgotten) return
    const draft = draftOf(this.#foreign ? EMPTY : this.#server)
    if (!this.#foreign) for (const step of this.#queue) apply(draft, step)
    const issues = this.#queue.filter((step) => step.issue)
    this.#state = {
      ...draft,
      connections: this.#foreign ? [] : this.#connections,
      mirrors: this.#foreign ? [] : this.#mirrors,
      requests: this.#foreign ? 0 : this.#requests,
      privacy: this.#privacy,
      approvals: this.#approvals,
      status: this.#foreign ? "otherAccount" : status,
      waiting: this.#queue.length - issues.length,
      waitingEvents: new Set(this.#queue.flatMap((step) => [...step.events.keys()])),
      issues,
      canUndo: this.#undo.length > 0,
      atRisk: !this.#kept && this.#queue.length > 0,
      owner: this.#owner,
    }
    for (const listener of this.#listeners) listener()
  }

  /** One write at a time, always of the latest state. */
  #save() {
    if (this.#forgotten) return
    this.#dirty = true
    this.#saving ??= this.#write().finally(() => (this.#saving = undefined))
  }
  async #write() {
    while (this.#dirty) {
      this.#dirty = false
      if (this.#wipe) await this.#disk?.clear().catch(() => {})
      this.#wipe = false
      if (!this.#workspace) continue
      const saved = { workspace: this.#workspace, account: this.#account, connections: this.#connections, mirrors: this.#mirrors, ...this.#server, queue: [...this.#queue] }
      const kept = this.#disk ? await this.#disk.save(saved).then(() => true, () => false) : false
      if (kept === this.#kept) continue
      this.#kept = kept
      this.#publish(this.#state.status)
    }
  }

  async #work(reload: boolean) {
    this.#reload ||= reload
    if (this.#busy || this.#forgotten) return
    this.#busy = true
    clearTimeout(this.#timer)
    try {
      if (!this.#loaded) await this.#restore()
      while (true) {
        if (!this.#signedIn) await this.#signIn()
        if (!this.#closed) {
          this.#unwatch ??= this.#api.watch(this.#workspace!, (id) => {
            if (!id || !this.#sent.has(id)) void this.refresh()
          })
        }
        const next = this.#nextStep()
        if (this.#reload) await this.#load()
        else if (next) await this.#send(next)
        else break
      }
      this.#failures = 0
      this.#publish("ready")
    } catch (error) {
      if (error instanceof OtherAccount) return this.#publish("otherAccount")
      if (error instanceof ApiError && error.kind === "unauthenticated") {
        // Someone else may sign in next.
        this.#endSession()
        return this.#publish("signedOut")
      }
      if (error instanceof ApiError && error.kind === "erased") {
        this.#endSession()
        return this.#publish("erased")
      }
      // Others may have changed something meanwhile, whoever starts the next attempt.
      this.#reload = true
      this.#publish("offline")
      if (!this.#closed) this.#timer = setTimeout(() => void this.#work(true), Math.min(this.#retryMs * 2 ** this.#failures++, MAX_RETRY_MS))
    } finally {
      this.#busy = false
    }
  }

  async #restore() {
    const saved = await this.#disk?.load().catch(() => undefined)
    this.#loaded = true
    if (!saved) return
    this.#workspace = saved.workspace
    this.#account = saved.account
    this.#server = { calendars: saved.calendars, events: saved.events }
    this.#connections = saved.connections ?? []
    this.#mirrors = saved.mirrors ?? []
    this.#queue = [...saved.queue, ...this.#queue]
  }

  async #signIn() {
    const session = this.#session
    // Asked first, because it also works offline, and nothing may be shown to the wrong person.
    const account = (await this.#api.account?.().catch(() => null)) ?? undefined
    if (account && this.#account) {
      if (account !== this.#account) this.#leave()
      else this.#foreign = false
    }
    if (this.#state.status === "loading") this.#publish("loading")
    const { workspaceId, privacy = {}, approvals = {} } = await this.#api.session(this.#workspace)
    if (session !== this.#session) return
    if (this.#workspace && this.#workspace !== workspaceId) this.#leave()
    this.#foreign = false
    this.#workspace = workspaceId
    this.#privacy = privacy
    this.#approvals = approvals
    this.#account = account ?? this.#account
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
    let loaded: Snapshot
    try {
      loaded = await this.#api.snapshot(this.#workspace!)
    } catch (error) {
      if (!(error instanceof ApiError && error.kind === "notFound") || this.#lost) throw error
      this.#lost = true
      return this.#endSession()
    }
    this.#lost = false
    const { calendars, events, connections = [], mirrors = [], requests = 0 } = loaded
    this.#connections = connections
    this.#mirrors = mirrors
    this.#requests = requests
    this.#server = { calendars: byId(calendars), events: byId(events) }
    this.#attempted.clear()
    this.#queue = withoutUndone(this.#queue, this.#server)
    this.#rebase()
    this.#publish("ready")
    this.#save()
  }

  async #send(step: Step) {
    let saved: Snapshot
    this.#attempted.add(step.action)
    this.#sent.add(step.id)
    if (this.#sent.size > REMEMBERED_IDS) this.#sent.delete(this.#sent.values().next().value!)
    try {
      saved = await this.#api.change(this.#workspace!, request(step))
    } catch (error) {
      const kind = error instanceof ApiError ? error.kind : "unavailable"
      if (kind === "unavailable" || kind === "unauthenticated" || kind === "erased") throw error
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
