import { type Api, ApiError, type Asking, type Assistant, type AssistantRequest, type Billing, type BillingCommand, type BrandCommand, type Calendar, type ChangeRequest, type Connection, type Mirror, type OwnBrand, type ConnectionCommand, type Failure, type Right, type SignInLeft, type Login, type Included, type PlanChoice } from "../src/api"
import type { BookingCommand, Setup } from "../src/booking/api"
import { same } from "../src/booking/draft"
import type { Shared, Takers, TeamBookingCommand, TeamCommand, TeamSetup, TeamView } from "../src/booking/team"
import type { CalendarEvent } from "../src/core"
import type { Disk, Saved } from "../src/disk"

export const HOME = "00000000-0000-4000-8000-000000000001"
/** The core only accepts UUIDs. */
export const A = "00000000-0000-4000-8000-00000000000a"
export const B = "00000000-0000-4000-8000-00000000000b"
export const CLOUD = "00000000-0000-4000-8000-0000000000c1"
export const SPORT = "00000000-0000-4000-8000-000000000002"

export class FakeDisk implements Disk {
  saved?: Saved
  broken = false
  async clear() {
    this.saved = undefined
  }
  async load() {
    return structuredClone(this.saved)
  }
  async save(saved: Saved) {
    if (this.broken) throw new Error("full")
    this.saved = structuredClone(saved)
  }
}

/** Behaves like the server: checks versions, applies each request once. */
export class FakeApi implements Api {
  calendars = new Map<string, Calendar>([[HOME, { id: HOME, name: "Persönlich", color: "blue", visible: true, version: 1 }]])
  events = new Map<string, CalendarEvent>()
  connections: Connection[] = []
  mirrors: Mirror[] = []
  copiesLeft = false
  commands: ConnectionCommand[] = []
  passwords: string[] = []
  refuseSignIn = false
  requests: ChangeRequest[] = []
  fail?: Failure
  loseAnswer = false
  refuse = false
  workspace = "ws"
  /** Who the device knows to be signed in, when it can tell. */
  user?: string | null
  loads = 0
  #seen = new Set<string>()
  #watching = new Set<(id?: string) => void>()

  async account() {
    return this.user ?? null
  }
  watch(_: string, onChange: (id?: string) => void) {
    this.#watching.add(onChange)
    return () => void this.#watching.delete(onChange)
  }
  /** What the server tells everyone. */
  announce(id?: string) {
    for (const onChange of this.#watching) onChange(id)
  }

  async connect(_: string, { provider, server, account, password }: Login) {
    this.#check()
    this.passwords.push(password)
    if (this.refuseSignIn) throw new ApiError("refused")
    const known = this.connections.find((one) => one.provider === provider && one.server === server && one.account === account)
    if (known) known.state = "ready"
    else this.connections.push({ id: this.connections.length ? crypto.randomUUID() : CLOUD, provider, server, account, state: "new", syncedAt: null, refused: [], unreadable: 0 })
  }
  async command(_: string, __: string, command: ConnectionCommand) {
    this.#check()
    this.commands.push(command)
    if (command.action !== "choose") return
    for (const one of this.connections.flatMap(({ calendars = [] }) => calendars)) if (one.id === command.calendar) one.chosen = command.chosen
  }
  async mirror(_: string, target: string, sources: string[], titled: string[], colors: Record<string, string>) {
    this.#check()
    this.mirrors = [...this.mirrors.filter((one) => one.target !== target), ...(sources.length ? [{ target, sources, titled, colors, refused: 0 }] : [])]
  }
  async disconnect(_: string, connection: string, anyway: boolean) {
    this.#check()
    if (this.copiesLeft && !anyway) throw new ApiError("left")
    this.connections = this.connections.filter((one) => one.id !== connection)
    for (const calendar of this.calendars.values()) {
      if (calendar.connection !== connection) continue
      this.calendars.delete(calendar.id)
      for (const event of this.events.values()) if (event.calendarId === calendar.id) this.events.delete(event.id)
    }
  }

  erased = false
  signInLeft: SignInLeft = "deleted"
  async erase(_ = "", anyway = false) {
    this.#check()
    if (this.copiesLeft && !anyway) throw new ApiError("left")
    this.erased = true
    this.calendars.clear()
    this.events.clear()
    return { signIn: this.signInLeft }
  }

  setup: Setup = { site: "https://app.example.com", page: null, schedules: [], offers: [], bookings: [], mail: true, email: "ada@example.org" }
  bookingCommands: BookingCommand[] = []
  previews: Parameters<Api["preview"]>[] = []
  async preview(...all: Parameters<Api["preview"]>) {
    this.previews.push(all)
    const [, offer, { from, to }] = all
    const at = new Date(Date.now() + 2 * 86_400_000)
    at.setUTCHours(10, 0, 0, 0)
    const slot = at.toISOString()
    return { name: "Ada", offer: { ...offer, places: [], travel: Boolean(offer.travel) }, slots: slot >= from && slot < to ? [slot] : [] }
  }
  /** Without plans, like most servers. */
  plan: Pick<Included, "plan" | "set"> & Partial<Included> = { plan: null, set: { buffers: true, travel: true, questions: true, teams: true, brand: true, syncedCalendars: null, offers: null } }
  planChoices: PlanChoice[] = []
  async included(_: string, choice?: PlanChoice): Promise<Included> {
    this.#check()
    const none = { offers: [], copies: [] }
    if (choice) {
      this.planChoices.push(choice)
      const { fits = [], paused, pausing = none } = this.plan
      const next = { ...pausing, ...(choice.action === "keepOffer" ? { offers: [...pausing.offers, ...fits].filter((id, i, all) => id !== choice.id && all.indexOf(id) === i) } : { copies: this.mirrors.flatMap(({ target, sources }) => sources.map((source) => ({ source, target }))).filter(({ source, target }) => source !== choice.source || target !== choice.target) }) }
      this.plan = { ...this.plan, pausing: next, ...(paused && { paused: next }) }
    }
    return structuredClone({ until: null, paused: none, pausing: none, fits: [], ...this.plan })
  }
  bill: Billing = { offer: "pro", plan: "personal", given: false, trial: null, trialOver: false, canTry: true, sells: true, terms: { de: "https://example.com/agb/", en: "https://example.com/terms/" }, price: { month: 600, year: 6000 }, people: 1, bought: null, invoices: false }
  billings: [string | undefined, BillingCommand | undefined][] = []
  async billing(_: string, team?: string, command?: BillingCommand) {
    this.#check()
    this.billings.push([team, command])
    if (command?.action === "try") Object.assign(this.bill, { trial: "2030-01-08T10:00:00Z", canTry: false })
    if (command?.action === "cancel" || command?.action === "resume") this.bill.bought!.ending = command.action === "cancel"
    return structuredClone(this.bill)
  }
  look: OwnBrand = { color: null, plain: false, logo: null, cover: null, included: true }
  looks: [string | undefined, BrandCommand][] = []
  async brand(_: string, team?: string, command?: BrandCommand) {
    this.#check()
    if (command) this.looks.push([team, command])
    if (command?.action === "style") Object.assign(this.look, { color: command.color, plain: command.plain })
    if (command?.action === "picture") this.look[command.picture] = command.image && `data:image/png;base64,${command.image}`
    return { ...this.look }
  }
  async booking(_: string, command?: BookingCommand) {
    this.#check()
    const { setup } = this
    const put = <T extends { id: string }>(all: T[], one: T) => (all.some(({ id }) => id === one.id) ? all.map((old) => (old.id === one.id ? one : old)) : [...all, one])
    if (command) this.bookingCommands.push(command)
    if (command?.action === "savePage") {
      if (command.page.handle === "taken") throw new ApiError("stale")
      setup.page = command.page
      if (!setup.schedules.length) setup.schedules = [{ id: "s1", name: "Arbeitszeit", tz: command.tz, home: "", weekly: Array.from({ length: 7 }, (_, day) => (day < 5 ? [[540, 1020] as [number, number]] : [])), days: {} }]
    }
    if (command?.action === "saveOffer" && command.was && !same(setup.offers.find(({ id }) => id === command.offer.id), command.was)) throw new ApiError("refused")
    if (command?.action === "saveOffer") setup.offers = put(setup.offers, command.offer)
    if (command?.action === "saveSchedule") setup.schedules = put(setup.schedules, command.schedule)
    if (command?.action === "deleteOffer") setup.offers = setup.offers.filter(({ id }) => id !== command.id)
    if (command?.action === "deleteSchedule") setup.schedules = setup.schedules.filter(({ id }) => id !== command.id)
    const status = { accept: "accepted", decline: "declined", cancel: "cancelled" } as const
    if (command && command.action in status) {
      const { id, action, reason = "" } = command as { id: string; action: keyof typeof status; reason?: string }
      setup.bookings = setup.bookings.map((one) => (one.id === id ? { ...one, status: status[action], reason } : one))
    }
    return structuredClone(setup)
  }

  /** The only team there can be, with what everyone in it sees. */
  view?: TeamView
  shared?: TeamSetup
  teamCommands: (TeamCommand | TeamBookingCommand)[] = []
  teamPreviews: Shared[] = []
  /** Who is free for a booking. */
  free: Record<string, Partial<Takers>> = {}
  async takers(_: string, team: string, of: string[]) {
    this.#inTeam(team)
    return of.map((id) => ({ id, people: [], someone: false, fixed: false, goesOn: false, ...this.free[id] }))
  }
  #inTeam(team: string) {
    this.#check()
    if (!this.view || !this.shared || this.view.id !== team) throw new ApiError("notFound")
    return { view: this.view, shared: this.shared }
  }
  async teams() {
    this.#check()
    return this.view ? [{ id: this.view.id, name: this.view.name, role: this.view.role }] : []
  }
  async foundTeam(_: string, name: string, own: string) {
    this.#check()
    const team = { id: "t1", name, role: "admin" as const }
    this.view = { ...team, members: [{ id: "u1", name: own, email: "ada@example.org", role: "admin", you: true }], invitations: [] }
    this.shared = { site: "https://app.example.com", mail: true, team, page: null, schedules: [], offers: [], people: [{ id: "u1", name: own, you: true, problems: ["hours", "calendar"], calls: [] }], seat: { scheduleId: null, calendarId: null }, bookings: [] }
    return structuredClone(this.view)
  }
  async team(_: string, team: string, command?: TeamCommand) {
    const { view, shared } = this.#inTeam(team)
    if (command) this.teamCommands.push(command)
    if (command?.action === "rename") view.name = shared.team.name = command.name
    if (command?.action === "invite") view.invitations.push({ id: "i1", email: command.email, role: command.role, expires: "2027-01-01T00:00:00Z", undelivered: false })
    if (command?.action === "withdraw") view.invitations = view.invitations.filter(({ id }) => id !== command.id)
    if (command?.action === "leave") this.view = this.shared = undefined
    if (command?.action === "remove") {
      view.members = view.members.filter(({ id }) => id !== command.id)
      shared.people = shared.people.filter(({ id }) => id !== command.id)
    }
    if (command?.action === "setRole") {
      if (command.role === "member" && !view.members.some(({ id, role }) => id !== command.id && role === "admin")) throw new ApiError("invalid")
      view.members = view.members.map((one) => (one.id === command.id ? { ...one, role: command.role } : one))
    }
    return structuredClone({ ...view, ...(command?.action === "invite" && { key: "geheim" }) })
  }
  letIn: Assistant[] = []
  async assistants() {
    this.#check()
    return { url: "https://app.example.com/mcp", assistants: structuredClone(this.letIn) }
  }
  async describeAssistant(_: string, request: AssistantRequest): Promise<Asking> {
    this.#check()
    if (!request.client_id) throw new ApiError("invalid")
    return { name: "Helper", host: "ai.example", rights: ["read", "events", "setup"], deny: "https://ai.example/back?error=access_denied" }
  }
  async admitAssistant(_: string, request: AssistantRequest, rights: Right[]) {
    this.#check()
    this.letIn.push({ id: A, name: "Helper", host: "ai.example", rights, createdAt: "2026-12-27T10:00:00Z", usedAt: null })
    return { url: `https://ai.example/back?code=1&state=${request.state}` }
  }
  async dismissAssistant(_: string, id: string) {
    this.#check()
    this.letIn = this.letIn.filter((one) => one.id !== id)
  }
  async invitation(_: string, key: string) {
    this.#check()
    if (key !== "geheim") throw new ApiError("notFound")
    return { team: "Studio Nord" }
  }
  async join(workspace: string, key: string, name: string) {
    const { team } = await this.invitation(workspace, key)
    return this.foundTeam(workspace, team, name)
  }
  async teamBooking(_: string, team: string, command?: TeamBookingCommand) {
    const { shared } = this.#inTeam(team)
    if (command) this.teamCommands.push(command)
    if (command?.action === "savePage") shared.page = command.page
    if (command?.action === "sit") shared.seat = { scheduleId: command.scheduleId, calendarId: command.calendarId }
    if (command?.action === "saveOffer") {
      const { offer } = command.shared
      if (command.was && !same(shared.offers.find((one) => one.offer.id === offer.id), command.was)) throw new ApiError("refused")
      shared.offers = [...shared.offers.filter((one) => one.offer.id !== offer.id), command.shared]
    }
    if (command?.action === "deleteOffer") shared.offers = shared.offers.filter(({ offer }) => offer.id !== command.id)
    if (command?.action === "saveSchedule") shared.schedules = [...shared.schedules.filter(({ id }) => id !== command.schedule.id), command.schedule]
    if (command?.action === "handOver") {
      const to = shared.people.find(({ id }) => id === command.to)
      if (!to) throw new ApiError("stale")
      shared.bookings = shared.bookings.map((one) => (one.id === command.id ? { ...one, hostId: to.id, host: to.name } : one))
    }
    if (command?.action === "accept") shared.bookings = shared.bookings.map((one) => (one.id === command.id ? { ...one, status: "accepted" } : one))
    return structuredClone(shared)
  }
  async teamPreview(workspace: string, team: string, shared: Shared, range: Parameters<Api["preview"]>[2]) {
    this.#inTeam(team)
    this.teamPreviews.push(structuredClone(shared))
    return this.preview(workspace, shared.offer, range)
  }

  /** What the device said it knows. */
  known?: string
  approvals: Record<string, string> = {}
  async session(known?: string) {
    this.known = known
    this.#check()
    return { workspaceId: this.workspace, privacy: { de: "https://example.com/datenschutz/", en: "https://example.com/privacy/" }, approvals: this.approvals }
  }
  async snapshot(workspace: string) {
    this.#check()
    if (workspace !== this.workspace) throw new ApiError("notFound")
    this.loads++
    return structuredClone({ calendars: [...this.calendars.values()], events: [...this.events.values()], connections: this.connections, mirrors: this.mirrors, requests: this.setup.bookings.filter(({ status }) => status === "pending").length })
  }
  async change(_: string, request: ChangeRequest) {
    this.#check()
    this.requests.push(request)
    if (this.refuse) throw new ApiError("invalid")
    const { calendars, events } = request
    if (!this.#seen.has(request.id)) {
      const stale = (known: Map<string, { version: number }>, item: { id: string; version: number }) => (known.get(item.id)?.version ?? 0) !== item.version
      if ([...events.upsert, ...events.delete].some((e) => stale(this.events, e))) throw new ApiError("stale")
      if ([...calendars.upsert, ...calendars.delete].some((c) => stale(this.calendars, c))) throw new ApiError("stale")
      const left = (id: string) => [...this.events.values()].some((e) => e.calendarId === id && !events.delete.some((gone) => gone.id === e.id))
      if (calendars.delete.some((c) => left(c.id))) throw new ApiError("stale")
      if (events.upsert.some((e) => !this.calendars.has(e.calendarId) && !calendars.upsert.some((c) => c.id === e.calendarId))) throw new ApiError("invalid")
      this.#seen.add(request.id)
      this.announce(request.id)
      for (const c of calendars.upsert) this.calendars.set(c.id, { ...c, version: c.version + 1 })
      for (const e of events.delete) this.events.delete(e.id)
      for (const e of events.upsert) this.events.set(e.id, { ...e, version: e.version + 1 })
      for (const c of calendars.delete) {
        this.calendars.delete(c.id)
        for (const e of this.events.values()) if (e.calendarId === c.id) this.events.delete(e.id)
      }
    }
    if (this.loseAnswer) {
      this.loseAnswer = false
      throw new ApiError("unavailable")
    }
    return structuredClone({
      calendars: calendars.upsert.flatMap((c) => this.calendars.get(c.id) ?? []),
      events: events.upsert.flatMap((e) => this.events.get(e.id) ?? []),
    })
  }
  #check() {
    if (this.fail) throw new ApiError(this.fail)
  }
}

export const event = (id: string, over: Partial<CalendarEvent> = {}): CalendarEvent => ({
  id,
  calendarId: HOME,
  title: id,
  location: "",
  notes: "",
  reminders: [],
  color: null,
  free: false,
  private: false,
  guests: [],
  answer: null,
  when: { kind: "timed", start: "2026-12-23T09:00", end: "2026-12-23T10:00", tz: "Europe/Berlin" },
  rule: null,
  exceptions: [],
  version: 0,
  ...over,
})
