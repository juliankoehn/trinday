import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { HoverCard, HoverCardContent } from "@ui-sdk/react/hover-card"
import { Popover, PopoverContent } from "@ui-sdk/react/popover"
import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import { createToaster, Toast, ToastAction, ToastRegion, ToastTitle } from "@ui-sdk/react/toast"
import { type MouseEvent, type PointerEvent, type ReactNode, useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react"
import { flushSync } from "react-dom"
import { type Api, ApiError, type Calendar, type Included } from "./api"
import { type Fixed, fixedBy, isOwn } from "./connections"
import { BookingArea, JoinTeam } from "./booking/Area"
import { dropInvitation, keptInvitation } from "./booking/team"
import { w } from "./booking/words"
import type { Disk } from "./disk"
import { firstHome, CALLS, callsWith, makesCalls } from "./calls"
import { type Answer, type CalendarEvent, changeEvent, createEvent, type Edit, type EventChanges, expand, meetingOf, type Occurrence, remindersOf, removeEvent, respondEvent, type Scope, viewTz, type When } from "./core"
import { addDays, addMonths, dayOf, minutesOf, now as readNow, rangeOf, timeAt, type View, weekday } from "./dates"
import { Agenda } from "./grid/Agenda"
import { DAY, type Items, keyOf, toItem, toWhen } from "./grid/item"
import { describeTime } from "./grid/label"
import { MonthGrid } from "./grid/MonthGrid"
import { cellAt, keyAt, pointer, type Slot } from "./grid/press"
import { TimeGrid } from "./grid/TimeGrid"
import { firstDay, format, isoWeek, t } from "./i18n"
import { CalendarSettings } from "./parts/CalendarSettings"
import { Mirrors } from "./parts/Mirrors"
import { Integrations } from "./parts/Integrations"
import { Editor, endsBeforeStart } from "./parts/Editor"
import { Sign, signOfService } from "./parts/brands"
import { EventCard } from "./parts/EventCard"
import { EventMenu, type MenuEntry } from "./parts/EventMenu"
import { Icon } from "./parts/icons"
import { Issues } from "./parts/Issues"
import { type Action, Palette } from "./parts/Palette"
import { EventSheet, PhoneHeader, PhoneNav, SideDrawer, useSwipe } from "./parts/Phone"
import { Billing } from "./parts/Billing"
import { PlanSettings, useIncluded } from "./parts/PlanSettings"
import { ProposeDialog, type Proposed } from "./parts/ProposeDialog"
import { PlanEnd, PlanNotice } from "./parts/PlanEnd"
import { Preferences } from "./parts/Preferences"
import { Connect } from "./parts/Assistants"
import { type Area, Rail } from "./parts/Rail"
import { UpdateNotice, useUpdates } from "./parts/Updates"
import { inSet, Sidebar } from "./parts/Sidebar"
import { type TaskChange, Tasks } from "./parts/Tasks"
import { usePhone } from "./phone"
import { type Quick, whenOfQuick } from "./quick"
import { contactsOf, invited, publicPart, mergeGuests } from "./guests"
import { exportFiles } from "./export"
import { adapt, defaultReminders } from "./reminders"
import { describeRule } from "./rule"
import { placesOf, useSettings, zoom } from "./settings"
import { joinMeeting, type Shell } from "./shell"
import { NewEvents } from "./parts/CalendarSettings"
import { WELCOME, Welcome, type WelcomeStep } from "./parts/Welcome"
import { type CalendarRoute, navigate, parse, type Section, usePath } from "./route"
import { isTask, lengthOf, type TaskEvent, taskFrom } from "./tasks"
import { AccountMenu, AccountSettings, DeleteAccountDialog, Deleting, OtherAccount, SignIn, SignInButton, SignOutDialog, useSignIn, useUser } from "./parts/Account"
import { cityOf } from "./zones"
import { inView, inZone, zoneOf } from "./when"
import { isHoliday, useHolidays } from "./holidays"
import { type Change, sameEvent, type State, Store } from "./store"

const NEW = "new"
const NO_ZONES: string[] = []
type EditorState = { key: string; event?: CalendarEvent; original: string | null; initial: Edit; edit: Edit; error?: string }
type Choices<T extends string> = { title: string; text: string; choices: { value: T; label: string; primary?: boolean }[] }
type Question = Choices<string> & { answer: (value?: string) => void }

const find = (key: string) => document.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)
/** Stays where it opened while the event below changes, and moves only when the grid scrolls. */
function anchorTo(key: string) {
  let first: { box: DOMRect; scroller?: Element | null; top: number; size: string } | undefined
  return {
    getBoundingClientRect() {
      const size = `${innerWidth}x${innerHeight}`
      if (first?.size !== size) {
        const el = find(key)
        if (!el) return first?.box ?? new DOMRect(innerWidth / 2, innerHeight / 3, 0, 0)
        const { x, y, width, height } = el.getBoundingClientRect()
        const scroller = el.closest("[data-scroll]")
        // Beside a wide event there is no room, so the popup covers its empty part.
        first = { box: new DOMRect(x, y, Math.min(width, 320), height), scroller, top: scroller?.scrollTop ?? 0, size }
      }
      const { box, scroller, top } = first
      return new DOMRect(box.x, box.y + top - (scroller?.scrollTop ?? 0), box.width, box.height)
    },
  }
}

const whenOf = (o: Occurrence, tz = viewTz()): When => (o.allDay ? { kind: "allDay", start: o.start, end: o.end } : { kind: "timed", start: o.start, end: o.end, tz })
/** On the clock of the event. Converting the shown time back would be wrong in the hour that comes twice in autumn. */
function ownWhen(o: Occurrence, event: CalendarEvent): When {
  if (!event.rule) return event.when
  if (event.when.kind === "allDay" || event.when.tz === viewTz()) return whenOf(o)
  const { tz } = event.when
  const day = dayOf(o.start)
  const own = expand([event], addDays(day, -2), addDays(day, 3), tz).occurrences.find((other) => other.original === o.original)
  return own ? whenOf(own, tz) : inZone(whenOf(o), tz)
}
const editOf = (o: Occurrence, event: CalendarEvent): Edit => ({ title: o.title, location: o.location, notes: o.notes, reminders: o.reminders, color: o.color, free: o.free, private: o.private, guests: o.guests, answer: o.answer, calendarId: o.calendarId, rule: event.rule, task: event.task, call: event.call, when: ownWhen(o, event) })

const occurrenceOf = ({ when, rule: _, task, call: ___, ownZone: __, ...edit }: Edit): Occurrence => ({
  ...edit, eventId: NEW, original: null, start: inView(when).start, end: inView(when).end, allDay: when.kind === "allDay", done: task ? task.done : null, meeting: meetingOf(edit.location, edit.notes),
})

/** Puts the user's edits on top of an event that changed elsewhere, or offers them as a new event when it is gone. */
function rebase(current: EditorState, event?: CalendarEvent): EditorState {
  const { initial, edit, original } = current
  const day = dayOf(initial.when.start)
  const o = event && expand([event], addDays(day, -400), addDays(day, 400)).occurrences.find((o) => o.original === original)
  // A task that was taken off the calendar has no date to find, but it still exists.
  const unplanned = event?.task && !event.task.planned
  if (!event || (!o && !unplanned)) return { key: NEW, original: null, initial, edit, error: t.gone }
  const { id: _, version: __, exceptions: ___, ...details } = event
  const next: Edit = o ? editOf(o, event) : details
  const touched = Object.entries(edit).filter(([name, value]) => JSON.stringify(value) !== JSON.stringify(initial[name as keyof Edit]))
  return { ...current, event, initial: next, edit: { ...next, ...Object.fromEntries(touched), guests: mergeGuests(initial.guests, edit.guests, next.guests) }, error: t.changedElsewhere }
}

function useNow(tz: string | null) {
  const [now, setNow] = useState(readNow)
  useEffect(() => {
    setNow(readNow())
    const timer = setInterval(() => setNow(readNow()), 10_000)
    return () => clearInterval(timer)
  }, [tz])
  return now
}

function useStored<T extends string>(name: string, fallback: T) {
  const [value, setValue] = useState(() => (localStorage.getItem(name) as T | null) ?? fallback)
  useEffect(() => localStorage.setItem(name, value), [name, value])
  return [value, setValue] as const
}

type AppProps = { api: Api; disk?: Disk; retryMs?: number; shell?: Shell; /** Shown above the sign-in. */ notice?: string }

/** Signing out starts anew, so nothing of the account stays on screen. */
export function App(props: AppProps) {
  const [{ run, notice }, setRun] = useState<{ run: number; notice?: string }>({ run: 0, notice: props.notice })
  return <Session key={run} {...props} notice={notice} fresh={run === 0} onSignedOut={(notice) => {
    navigate({ area: "calendar" }, true)
    setRun({ run: run + 1, notice })
  }} />
}

type Leaving = { notice?: string; /** Nobody signed out here since the page opened. */ fresh: boolean; onSignedOut: (notice?: string) => void }

function Session({ api, disk, retryMs, shell, ...leaving }: AppProps & Leaving) {
  const [store] = useState(() => new Store(api, disk, retryMs))
  const state = useSyncExternalStore(store.subscribe, store.get)
  useEffect(() => {
    void store.refresh()
    const events = ["focus", "online"]
    for (const name of events) window.addEventListener(name, store.refresh)
    return () => {
      events.forEach((name) => window.removeEventListener(name, store.refresh))
      store.close()
    }
  }, [store])
  // An open editor or a copied event of someone else must not end up in this account.
  return <Calendars key={state.owner} store={store} state={state} shell={shell} {...leaving} />
}

function Calendars({ store, state, shell, notice, fresh, onSignedOut }: { store: Store; state: State; shell?: Shell } & Leaving) {
  const [settings, setSettings] = useSettings()
  const [toaster] = useState(() => createToaster())

  const now = useNow(settings.tz)
  const today = dayOf(now)
  const path = usePath()
  const route = useMemo(() => parse(path), [path])
  const area = route.area
  /** How far someone new has come. Kept, because the way to Google or Microsoft leaves this page. */
  const [welcome, setWelcome] = useStored<WelcomeStep | "new" | "done">("welcome", "new")
  const phone = usePhone()
  // A week is too narrow to start with on a phone. Both keep their own.
  const [started] = useState(phone)
  const [lastView, setLastView] = useStored<View>(started ? "phoneView" : "view", started ? "days" : "week")
  const [lastCount, setLastCount] = useStored<string>("days", "3")
  /** Where the calendar stays while another area is open. */
  const place = useRef<CalendarRoute>({ area: "calendar" })
  if (route.area === "calendar") place.current = route
  // Named from the start, so that going back finds the view that was there.
  useEffect(() => {
    if (route.area === "calendar" && !route.view) navigate({ area: "calendar", view: lastView, count: Number(lastCount) }, true)
  }, [route])
  const view = place.current.view ?? lastView
  const day = place.current.day ?? today
  const count = String(place.current.count ?? lastCount)
  useEffect(() => {
    setLastView(view)
    setLastCount(count)
  }, [view, count])
  const [sidebar, setSidebar] = useStored<"open" | "closed">("sidebar", "open")
  /** The agenda grows by 30 days at a time and starts anew with another day. */
  const [agenda, setAgenda] = useState({ day, days: 30 })
  const { from, days, columns } = useMemo(
    () => rangeOf(view, day, { firstDay, weekends: settings.weekends, count: view === "agenda" ? (agenda.day === day ? agenda.days : 30) : Number(count) }),
    [view, day, settings.weekends, count, agenda],
  )

  const isHours = view === "day" || view === "days" || view === "week"

  const [editor, setEditor] = useState<EditorState>()
  const [pending, setPending] = useState<{ key: string; edit: Edit }>()
  const [question, setQuestion] = useState<Question>()
  const [preview, setPreview] = useState<string>()
  /** On a phone: the sidebar over the calendar, and the event whose details are up. */
  const [drawer, setDrawer] = useState(false)
  const [sheet, setSheet] = useState<string>()
  const [deciding, setDeciding] = useState(false)
  const [dialog, setDialog] = useState<"palette">()
  /** Counts how often the editor opened, so each time finds its place anew. */
  const [opened, setOpened] = useState(0)

  const [taskPanel, setTaskPanel] = useStored<"open" | "closed">("tasks", "closed")
  // On a phone they cover the calendar, so it never starts with them.
  const [taskPage, setTaskPage] = useState<"open" | "closed">("closed")
  const [tasks, setTasks] = phone ? [taskPage, setTaskPage] : [taskPanel, setTaskPanel]
  const calendars = useMemo(() => [...state.calendars.values()], [state.calendars])
  const writable = useMemo(() => calendars.filter((calendar) => !calendar.readOnly), [calendars])
  const own = useMemo(() => calendars.filter(isOwn), [calendars])
  const holidays = useHolidays(placesOf(settings), settings.hiddenHolidays, from, addDays(from, days))
  const calendarOf = (id: string) => state.calendars.get(id) ?? holidays.calendars.get(id)
  const eventOf = (id: string) => state.events.get(id) ?? holidays.events.get(id)
  const fixedOf = (event?: CalendarEvent) => event && fixedBy(event, calendarOf(event.calendarId))
  const visible = useMemo(() => [...state.events.values()].filter((event) => state.calendars.get(event.calendarId)?.visible), [state.events, state.calendars])
  const saved = useMemo(() => {
    const { occurrences, failed } = expand(visible, from, addDays(from, days))
    return { occurrences: [...occurrences, ...holidays.occurrences], failed }
  }, [visible, holidays, from, days, settings.tz])

  const loaded = state.status !== "loading" || state.calendars.size > 0
  /** Pages shown instead of the calendar. */
  const [leaving, setLeaving] = useState<"leaving" | "deleting">()
  const [askDelete, setAskDelete] = useState(false)
  /** The provider did not take all copies back, so the user decides. */
  const [copiesLeft, setCopiesLeft] = useState(false)
  const [askSignOut, setAskSignOut] = useState(false)
  const signedOut = state.status === "signedOut"
  const user = useUser(shell?.account, signedOut)
  const gate = leaving ?? (state.status === "erased" ? "leaving" : state.status === "otherAccount" ? "other" : state.status === "signedOut" && (!state.calendars.size || area === "connect") ? "signIn" : undefined)
  const away = state.status === "offline" || state.status === "signedOut"
  const updates = useUpdates(shell?.updates)
  const signIn = useSignIn(shell?.account, (account) => {
    if (!account.kept) toaster(t.signInNotKept)
    void store.signedIn()
  })
  /** A browser goes straight to the sign-in, unless there is something to say first. */
  const direct = gate === "signIn" && fresh && !notice && !!shell?.account?.leaves
  useEffect(() => {
    if (direct) void shell!.account!.signIn(true)
  }, [direct])
  // Whoever has calendars or events already knows their way around, and an invitation comes first.
  const isNew = welcome === "new" && !!shell?.account && !gate && state.status === "ready" && !state.connections.length && !state.events.size && !keptInvitation()
  useEffect(() => {
    if (isNew) setWelcome("calendars")
  }, [isNew])
  const arriving = gate ? undefined : isNew ? "calendars" : WELCOME.find((one) => one === welcome)
  /** The page has to be back before it can show a message. */
  const stay = (why: string) => {
    flushSync(() => setLeaving(undefined))
    toaster(why)
  }
  const signOut = async () => {
    setLeaving("leaving")
    try {
      await shell!.account!.signOut()
    } catch {
      return stay(t.signOutFailed)
    }
    await clear()
  }
  const clear = async (notice?: string) => {
    // Whoever signs in next was not invited.
    dropInvitation()
    // They may be new here.
    localStorage.removeItem("welcome")
    shell?.plan?.([])
    // If this fails, the disk does it before its next load.
    await store.forget().catch(() => {})
    shell?.account?.tellTabs?.()
    onSignedOut(notice)
  }
  useEffect(
    () =>
      shell?.account?.onTold?.(() => {
        setLeaving("leaving")
        dropInvitation()
        void store.forget().catch(() => {}).then(() => onSignedOut())
      }),
    [shell, store],
  )
  const unkept = shell?.account?.leaves && state.atRisk && !leaving
  useEffect(() => {
    if (!unkept) return
    const ask = (event: BeforeUnloadEvent) => event.preventDefault()
    addEventListener("beforeunload", ask)
    return () => removeEventListener("beforeunload", ask)
  }, [unkept])
  const deleteAccount = async () => {
    setLeaving("deleting")
    try {
      const left = await store.erase(copiesLeft)
      // The account is gone, so what the keyring still holds is worth nothing.
      await shell?.account?.signOut(true).catch(() => {})
      await clear(t.accountGone[left])
    } catch (reason) {
      if (reason instanceof ApiError && reason.kind === "left") {
        flushSync(() => setLeaving(undefined))
        setCopiesLeft(true)
        return setAskDelete(true)
      }
      stay(t.deleteAccountFailed)
    }
  }
  const erased = state.status === "erased" && !leaving
  useEffect(() => {
    if (!erased) return
    setLeaving("leaving")
    void (async () => {
      await shell?.account?.signOut(true).catch(() => {})
      await clear(t.accountGone.elsewhere)
    })()
  }, [erased])
  /** Says how it went. */
  const saveExport = async () => {
    try {
      // Only the server has it.
      const [booking, brand] = await Promise.all([store.booking().catch(() => undefined), store.brand().catch(() => undefined)])
      const { files, failed } = exportFiles(state, user, new Date(), booking, brand)
      await shell!.exports!.save(t.exportFolder(today), files)
      return { saved: true, text: [t.exported(failed), !(booking && brand) && w.notExported].filter(Boolean).join(" ") }
    } catch {
      return { saved: false, text: t.exportFailed }
    }
  }
  const exportData = async () => {
    const { saved, text } = await saveExport()
    toaster(text, saved ? shell?.exports?.show && { action: { label: t.openFolder, onAction: shell.exports.show } } : undefined)
  }
  const hour = now.slice(0, 13)
  useEffect(() => shell?.background?.(settings.background), [shell, settings.background])
  // Hiding a calendar tidies the view. Its reminders still count.
  useEffect(() => {
    if (!shell?.plan || !loaded) return
    shell.plan(settings.notify ? remindersOf([...state.events.values()], Date.now() - 86_400_000, Date.now() + 8 * 86_400_000) : [])
  }, [shell, loaded, state.events, hour, settings.notify, settings.tz])

  /** The call that is on or starts within ten minutes. */
  const running = useMemo(() => {
    const soon = timeAt(today, minutesOf(now) + 10)
    const calls = expand(visible, today, addDays(today, 2)).occurrences.filter((o) => o.meeting && !o.allDay && o.answer !== "declined" && o.start <= soon && now < o.end)
    return calls.sort((a, b) => b.start.localeCompare(a.start))[0]
  }, [visible, today, now, settings.tz])

  /** The next date of everything that waits for an answer. */
  const unanswered = useMemo(() => {
    const open = [...state.events.values()].filter((event) => fixedOf(event) === "invitation")
    if (!open.length) return []
    const single = open.filter((event) => !event.rule).flatMap((event) => {
      const day = dayOf(event.when.start)
      return expand([event], addDays(day, -2), addDays(day, 3)).occurrences
    })
    return [...single, ...expand(open.filter((event) => event.rule), today, addDays(today, 366)).occurrences].filter((o) => o.answer === "open").sort((a, b) => a.start.localeCompare(b.start))
  }, [state.events, state.calendars, today, settings.tz])
  const invitations = useMemo(() => {
    const ahead = unanswered.filter((o) => o.end > now)
    return ahead.filter((o, at) => ahead.findIndex((other) => other.eventId === o.eventId) === at)
  }, [unanswered, now])
  const editorOpen = editor !== undefined
  const contacts = useMemo(() => (editorOpen ? contactsOf(state.events.values()) : []), [editorOpen, state.events])

  /** What is on screen: saved events, with the one being edited as it will look. */
  const draft = editor && !fixedOf(editor.event) ? editor : pending
  const occurrences = useMemo(() => {
    if (!draft) return saved.occurrences.toSorted((a, b) => a.start.localeCompare(b.start))
    const [eventId, original] = draft.key === NEW ? [NEW, null] : [draft.key.split("|")[0], draft.key.split("|")[1] || null]
    const shown: Occurrence = { ...occurrenceOf(draft.edit), eventId, original, title: draft.edit.title || (draft.key === NEW ? t.newEventTitle : "") }
    const valid = !endsBeforeStart(draft.edit)
    return [...saved.occurrences.filter((o) => !valid || keyOf(o) !== draft.key), ...(valid ? [shown] : [])].sort((a, b) => a.start.localeCompare(b.start))
  }, [saved, draft])
  const disputed = useMemo(() => new Set([...state.issues.flatMap((step) => [...step.events.keys()]), ...state.connections.flatMap((connection) => connection.refused)]), [state.issues, state.connections])
  const stateOf = (id: string) => (disputed.has(id) ? "issue" : away && state.waitingEvents.has(id) ? "waiting" : undefined)
  const idOf = (o: Occurrence) => (o.eventId === NEW ? NEW : keyOf(o))
  const items = useMemo<Items>(
    () => Object.fromEntries(occurrences.map((o) => [idOf(o), { ...toItem(o, calendarOf(o.calendarId)?.color ?? "gray", from), id: idOf(o), state: stateOf(o.eventId), fixed: Boolean(fixedOf(eventOf(o.eventId))), minutes: state.events.get(o.eventId)?.task?.minutes }])),
    [occurrences, state, holidays, from],
  )

  const places = useMemo(() => new Map(occurrences.map((o) => [idOf(o), o.location === o.meeting?.url ? t.services[o.meeting.service] : o.location])), [occurrences])

  /** Others already know about the latest action. */
  const told = useRef(false)
  function undo() {
    toaster.dismiss()
    if (told.current) toaster(t.notUndoable)
    else if (store.undo()) toaster(t.undone)
    told.current = false
  }
  /** The offer to undo always means the latest action, so the next one replaces it. */
  const act = (change: Change, text?: string, final = false) => {
    toaster.dismiss()
    told.current = final
    const action = store.run(change, final)
    if (text) toaster(text, final ? undefined : { action: { label: t.undo, onAction: () => void (store.undo(action) || toaster(t.stale)) } })
  }
  const ask = <T extends string>(choices: Choices<T>) =>
    new Promise<T | undefined>((resolve) =>
      setQuestion({
        ...choices,
        answer: (value) => {
          setQuestion(undefined)
          resolve(value as T | undefined)
        },
      }),
    )
  const askDeletion = async (title: string, text: string, label = t.delete) => (await ask({ title, text, choices: [{ value: "delete", label, primary: true }] })) === "delete"
  /** Others lose it too, which is easy to forget. */
  const sharedNote = (event: CalendarEvent) => (state.calendars.get(event.calendarId)?.shared ? ` ${t.deleteShared}` : "")
  const askScope = (title: string, scopes: Scope[], more = "") => ask({ title, text: `${t.whichDates}${more}`, choices: scopes.map((value) => ({ value, label: t.scope[value] })) })
  /** Nothing reaches other people without the user knowing. */
  const askGuests = async (count: number, what: keyof typeof t.tellGuests, more = "") =>
    count === 0 || (await ask({ title: t.tellGuests[what](count), text: `${t.tellText}${more}`, choices: [{ value: "send", label: t.send[what], primary: true }] })) === "send"
  /** `told`: others hear of it, so it cannot be undone. */
  const actEvents = (make: () => EventChanges, text?: string, told = false) => {
    try {
      act({ events: make() }, text, told)
      return "done"
    } catch {
      return "invalid"
    }
  }

  /** `event` is the version the edit was made on. */
  async function change(key: string, event: CalendarEvent, original: string | null, edit: Edit) {
    if (fixedOf(event)) return "fixed"
    if (!sameEvent(event, store.get().events.get(event.id))) return "outdated"
    // A planned task takes as long as its place on the calendar.
    if (edit.task?.planned && edit.when.kind === "timed") edit = { ...edit, task: { ...edit.task, minutes: lengthOf(edit.when.start, edit.when.end) } }
    let scope: Scope | undefined = "all"
    if (event.rule) {
      setPending({ key, edit })
      scope = await askScope(t.changeSeries, edit.rule === event.rule ? ["this", "following", "all"] : ["following", "all"])
    }
    const before = known(key)
    // Splitting a series invites everyone to the new part.
    const count = scope && !(scope !== "following" && before && publicPart(editOf(before.o, before.event)) === publicPart(edit)) ? invited(event, edit) : 0
    if (count) setPending({ key, edit })
    const agreed = scope && (await askGuests(count, "change", scope === "following" ? ` ${t.tellFollowing}` : ""))
    setPending(undefined)
    if (!scope || !agreed) return "cancelled"
    const latest = store.get().events.get(event.id)
    if (!latest || !sameEvent(event, latest)) return "outdated"
    return actEvents(() => changeEvent(latest, original, scope, edit), t.changed, count > 0)
  }

  async function remove(key: string) {
    const o = saved.occurrences.find((o) => keyOf(o) === key)
    const event = o && (store.get().events.get(o.eventId) ?? holidays.events.get(o.eventId))
    if (!event) return
    const fixed = fixedOf(event)
    if (fixed && fixed !== "invitation") return void toaster(t.fixed[fixed])
    const opened = editing.current
    const back = () => setEditor((now) => now ?? opened)
    setEditor(undefined)
    if (fixed) {
      if (!(await askDeletion(t.deleteInvitation, event.rule ? t.deleteInvitationSeriesText : t.deleteInvitationText))) return back()
      if (!sameEvent(event, store.get().events.get(event.id))) return void toaster(t.stale)
      return act({ events: { delete: [event.id] } }, t.deleted, true)
    }
    const count = invited(event)
    const scope = event.rule ? await askScope(t.deleteSeries, ["this", "following", "all"], sharedNote(event)) : "all"
    // Each deletion is confirmed once: by the choice of dates, by the word to the guests or here.
    const agreed = scope && (event.rule || count ? await askGuests(count, "cancel") : await askDeletion(event.task ? t.deleteTask : t.deleteEvent, `${t.deleteText(event.title || t.untitled)}${sharedNote(event)}`))
    if (!scope || !agreed) return back()
    if (sameEvent(event, store.get().events.get(event.id))) actEvents(() => removeEvent(event, o.original, scope), event.task ? t.taskDeleted : t.deleted, count > 0)
    else toaster(t.stale)
  }

  /** Whether the user meant it. */
  async function removeTask(task: CalendarEvent) {
    if (!(await askDeletion(t.deleteTask, t.deleteText(task.title || t.untitled)))) return false
    const latest = store.get().events.get(task.id)
    if (latest) actEvents(() => removeEvent(latest, null, "all"), t.taskDeleted)
    return true
  }

  async function respond(key: string, answer: Answer) {
    const found = known(key)
    if (!found?.o.answer || fixedOf(found.event) !== "invitation") return
    const { o, event } = found
    const scope = event.rule ? await askScope(t.answerSeries, ["this", "all"]) : "all"
    if (!scope) return
    if (!sameEvent(event, store.get().events.get(event.id))) return void toaster(t.stale)
    actEvents(() => ({ upsert: [respondEvent(event, scope === "this" ? o.original : null, answer)], delete: [] }), t.answered[answer], true)
  }

  const [proposing, setProposing] = useState<Occurrence>()
  /** Only Microsoft passes such a wish on, and only in the calendar of the one who was invited. */
  function canPropose(o: Occurrence) {
    const calendar = state.calendars.get(o.calendarId)
    const provider = state.connections.find((one) => one.id === calendar?.connection)?.provider
    return provider === "microsoft365" && !calendar?.shared && !o.allDay && o.end > now && state.status === "ready"
  }
  async function propose({ eventId, calendarId, original }: Occurrence, time: Proposed) {
    try {
      await store.command(state.calendars.get(calendarId)!.connection!, { action: "propose", event: eventId, original, ...time })
      setProposing(undefined)
      toaster(t.propose.sent)
    } catch (error) {
      toaster(error instanceof ApiError && error.kind === "refused" ? t.propose.refused : t.propose.failed)
    }
  }

  const known = (key?: string) => {
    const o = saved.occurrences.find((o) => keyOf(o) === key)
    const event = o && (store.get().events.get(o.eventId) ?? holidays.events.get(o.eventId))
    return event && { o, event }
  }
  /** Changes one thing about an event without opening it. */
  async function mark(key: string, part: Partial<Edit>) {
    const found = known(key)
    if (found && isHoliday(found.event.calendarId)) return
    // Colours exist only in this app. On a series they count for all of it.
    if (found && part.color !== undefined && fixedOf(found.event)) {
      const { color } = part
      const exceptions = found.event.exceptions.map((one) => (one.details ? { ...one, details: { ...one.details, color } } : one))
      return act({ events: { upsert: [{ ...found.event, color, exceptions }] } }, t.changed)
    }
    if (found && (await change(key, found.event, found.o.original, { ...editOf(found.o, found.event), ...part })) === "outdated") toaster(t.stale)
  }

  /** Where new events go. */
  const homeOf = (): Calendar | undefined => writable.find(({ id }) => id === settings.homeCalendar) ?? firstHome(writable)
  /** A copy is a single event of its own, even when it comes from a series. */
  const [clipboard, setClipboard] = useState<Edit>()
  const copyOf = (key?: string): Edit | undefined => {
    const found = known(key)
    if (!found) return
    const edit = editOf(found.o, found.event)
    const home = writable.some((calendar) => calendar.id === edit.calendarId) ? edit.calendarId : homeOf()?.id
    return home === undefined ? undefined : { ...edit, calendarId: home, rule: null, guests: [], answer: null, task: found.event.task && { ...found.event.task, done: false } }
  }
  function copy(key: string) {
    setClipboard(copyOf(key))
    toaster(t.copied)
  }
  const add = (edit: Edit, text = t.created) => actEvents(() => createEvent(edit), text)
  const duplicate = (key: string) => {
    const edit = copyOf(key)
    if (edit) add(edit)
  }
  /** Puts the copy where the pointer is: the time counts among the hours, elsewhere only the day. */
  function paste(at = cellAt(pointer.x, pointer.y)) {
    if (!clipboard) return
    const target = at ? addDays(from, at.day) : day
    const o = { ...toItem(occurrenceOf(clipboard), "", target), day: 0 }
    const startMin = at?.minute === undefined || o.days ? o.startMin : Math.floor(at.minute / 30) * 30
    add({ ...clipboard, when: toWhen({ ...o, startMin, endMin: startMin + o.endMin - o.startMin }, target, viewTz()) })
  }

  /** Changes a task from the list, where it may have no place on the calendar. */
  const saveTask = (id: string, { task, ...change }: TaskChange, text?: string) => {
    const event = store.get().events.get(id)
    if (!event || !isTask(event)) return void toaster(t.gone1)
    const { id: _, exceptions: __, version: ___, ...edit } = event
    actEvents(() => changeEvent(event, null, "all", { ...edit, ...change, task: { ...event.task, ...task }, ownZone: true }), text)
  }
  const setDone = (task: TaskEvent, done: boolean) => saveTask(task.id, { task: { done } }, done ? t.taskIsDone : undefined)
  const unplan = (task: TaskEvent) => saveTask(task.id, { task: { planned: false } }, t.unplanned)
  function plan(task: TaskEvent, { day, minute, month }: Slot) {
    const { minutes, planned } = task.task
    const { start, end, kind } = inView(task.when)
    const timed = kind === "timed" && { startMin: minutesOf(start), endMin: minutesOf(start) + lengthOf(start, end) }
    const place = minute !== undefined ? { day, startMin: minute, endMin: minute + minutes } : month && planned && timed ? { day, ...timed } : { day, days: 1, startMin: 0, endMin: 0 }
    const when = toWhen(place, from, viewTz())
    const allDay = when.kind === "allDay"
    const usual = defaultReminders(state.calendars.get(task.calendarId), settings, allDay)
    const reminders = !planned && !task.reminders.length ? usual : allDay === (kind === "allDay") ? task.reminders : adapt(task.reminders, allDay)
    saveTask(task.id, { when, reminders, task: { planned: true } }, t.planned)
  }
  const [openTask, setOpenTask] = useState<string>()
  function showTask(id: string) {
    look({})
    setTasks("open")
    setOpenTask(id)
  }
  function addTask(line: string) {
    const { calendar, ...found } = taskFrom(line, readNow(), own.map((one) => one.name))
    const edit = blank(found.when, own.find((one) => one.name === calendar) ?? own.find((one) => one.visible) ?? own[0])
    if (edit) add({ ...edit, ...found, reminders: found.task.planned ? edit.reminders : [] }, t.taskCreated)
  }

  const move = async (key: string, when: When, copying = false) => {
    const found = known(key)
    if (!found) return
    const { o, event } = found
    const edit = copying ? copyOf(key) : editOf(o, event)
    if (!edit) return
    const allDay = when.kind === "allDay"
    const reminders = allDay === o.allDay ? edit.reminders : adapt(edit.reminders, allDay)
    if (copying) return void add({ ...edit, when, reminders })
    const result = await change(key, event, o.original, { ...edit, when, reminders })
    if (result === "outdated") toaster(t.stale)
    if (result === "invalid") toaster(t.notMoved)
    if (result === "fixed") toaster(t.fixed[fixedOf(event)!])
  }

  /** Returns whether the editor could be closed. */
  async function save(current: EditorState) {
    const { key, event, original, initial, edit } = current
    if (endsBeforeStart(edit)) return false
    setEditor((now) => (now?.key === key ? undefined : now))
    if (event && JSON.stringify(edit) === JSON.stringify(initial)) return true
    let result: string
    if (event) result = await change(key, event, original, { ...edit, ownZone: true })
    else {
      const count = invited(edit)
      if (count) setPending({ key, edit })
      result = (await askGuests(count, "invite")) ? actEvents(() => createEvent(edit), t.created, count > 0) : "cancelled"
      setPending(undefined)
    }
    if (result === "cancelled") setEditor(current)
    if (result === "invalid") setEditor({ ...current, error: t.notSaved })
    if (result === "fixed") toaster(t.fixed[fixedOf(event)!])
    if (result === "outdated") setEditor(rebase(current, store.get().events.get(event!.id)))
    return result === "done"
  }

  /** The click that closes an editor may also ask for another one, which has to wait for the outcome. */
  const closing = useRef<Promise<boolean>>(undefined)
  const latest = useRef<{ open: typeof open; create: typeof create }>(undefined)
  latest.current = { open, create }
  function occupied(retry: () => void) {
    if (!closing.current) return editor !== undefined || question !== undefined
    void closing.current.then((closed) => closed && setTimeout(retry))
    return true
  }

  function open(key: string) {
    if (occupied(() => latest.current!.open(key))) return
    const o = saved.occurrences.find((o) => keyOf(o) === key)
    const event = o && (store.get().events.get(o.eventId) ?? holidays.events.get(o.eventId))
    if (!event) return
    setPreview(undefined)
    const edit = editOf(o, event)
    setOpened((n) => n + 1)
    setEditor({ key, event, original: o.original, initial: edit, edit })
  }

  /** A finger cannot rest on an event, so there the details come first. */
  const show = (key: string) => (phone ? setSheet(key) : open(key))

  /** A new event as the calendar and the settings want it. */
  function blank(when: When, home = homeOf()): Edit | undefined {
    if (!home) return
    // A new event must be visible, even if every calendar is hidden.
    if (!home.visible) act({ calendars: { upsert: [{ ...home, visible: true }] } })
    return { title: "", location: "", notes: "", reminders: defaultReminders(home, settings, when.kind === "allDay"), color: null, free: false, private: false, guests: [], answer: null, rule: null, calendarId: home.id, when }
  }
  function addQuick(quick: Quick) {
    const when = whenOfQuick(quick, readNow(), viewTz())
    const edit = blank(when, writable.find((calendar) => calendar.name === quick.calendar))
    if (!edit) return
    goTo(dayOf(when.start))
    add({ ...edit, title: quick.title, location: quick.location, rule: quick.rule })
  }

  /** Weekends can be hidden in these views, so such a day is shown on its own. */
  const isHidden = (day: string) => !settings.weekends && ["week", "two", "month"].includes(view) && weekday(day) > 5
  function goTo(day: string, replace?: boolean) {
    look({ day, ...(isHidden(day) && { view: "day" }) }, replace)
  }
  /** Shows the calendar, with whatever changes. */
  function look(part: { view?: View; day?: string; count?: number }, replace?: boolean) {
    calm()
    setDrawer(false)
    // There is no room beside each other.
    if (phone) setTasks("closed")
    const next = { view, day, count: Number(count), ...part }
    navigate({ area: "calendar", view: next.view, count: next.count, ...(next.day !== today && { day: next.day }) }, replace)
  }
  const [billed, setBilled] = useState(0)
  const [chosen, setChosen] = useState<Included>()
  const included = useIncluded(store, state.status === "ready", `${billed} ${route.area} ${today} ${JSON.stringify(state.mirrors)}`, chosen)
  const configure = (section: Section, integration?: string) => {
    calm()
    setDrawer(false)
    navigate({ area: "settings", section, integration })
  }

  function create(when: When) {
    if (occupied(() => latest.current!.create(when))) return
    const { kind, text } = settings.usualPlace
    const usual = when.kind === "timed" ? kind : "none"
    const call = CALLS.find((one) => one === usual)
    const able = writable.filter((calendar) => call && makesCalls(state.connections, call, calendar))
    const home = able.find(({ id }) => id === homeOf()?.id) ?? firstHome(able)
    const plain = blank(when, home)
    if (!plain) return
    const edit = { ...plain, ...(home && { call }), ...(usual === "text" && { location: text.trim() }) }
    setPreview(undefined)
    setOpened((n) => n + 1)
    setEditor({ key: NEW, original: null, initial: edit, edit })
  }
  const createAt = ({ day, minute }: { day: number; minute?: number }) => {
    const startMin = Math.min(DAY - 60, Math.floor((minute ?? 0) / 30) * 30)
    create(toWhen(minute === undefined ? { day, days: 1, startMin: 0, endMin: 0 } : { day, startMin, endMin: startMin + 60 }, from, viewTz()))
  }
  const createNow = () => {
    const at = day === today || (from <= today && today < addDays(from, days)) ? today : day
    const start = at === today ? Math.min(1380, Math.ceil((minutesOf(now) + 1) / 30) * 30) : 540
    if (at !== day || isHidden(at)) flushSync(() => goTo(at))
    const scroller = document.querySelector("[data-scroll]")
    // Only an early or late event needs scrolling.
    if (scroller && isHours) {
      const top = (start / 60) * settings.hour
      if (top < scroller.scrollTop || top + settings.hour > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = top - settings.hour
    }
    create({ kind: "timed", start: timeAt(at, start), end: timeAt(at, start + 60), tz: viewTz() })
  }

  /** Goes to a date anywhere in the calendar and opens it once it is on screen. */
  const [wanted, setWanted] = useState<string>()
  function reveal(key: string) {
    const [id, original] = key.split("|")
    const event = store.get().events.get(id)
    if (!event) return void toaster(t.gone1)
    const at = dayOf(original || event.when.start)
    const o = expand([event], addDays(at, -400), addDays(at, 400)).occurrences.find((o) => keyOf(o) === key)
    if (!o) return void toaster(t.gone1)
    const calendar = store.get().calendars.get(event.calendarId)
    if (calendar && !calendar.visible) act({ calendars: { upsert: [{ ...calendar, visible: true }] } })
    setDialog(undefined)
    goTo(dayOf(o.start))
    setWanted(key)
  }
  const revealed = useRef(reveal)
  revealed.current = reveal
  useEffect(() => shell?.onShow?.((key) => revealed.current(key)), [shell])
  useEffect(() => {
    if (!wanted) return
    setWanted(undefined)
    if (!saved.occurrences.some((o) => keyOf(o) === wanted)) return
    find(wanted)?.scrollIntoView({ block: "center" })
    show(wanted)
  }, [wanted, saved, area])

  const go = (next: Area) => (next === "calendar" ? look({}) : next === "bookings" ? navigate({ area: "bookings", tab: "offers" }) : configure("general"))
  /** Runs something that needs the calendar on screen. */
  const inCalendar = (run: () => void) => () => {
    if (area !== "calendar" || (phone && tasks === "open")) flushSync(() => go("calendar"))
    run()
  }

  const toggleTasks = () => {
    const show = area !== "calendar" || tasks === "closed"
    look({})
    setTasks(show ? "open" : "closed")
  }

  // Typing a date passes through others, so the calendar waits for the typing to end.
  const editedDay = editor && dayOf(inView(editor.edit.when).start)
  useEffect(() => {
    if (!editedDay || editedDay < "1900" || (editedDay >= from && editedDay < addDays(from, days))) return
    const timer = setTimeout(() => goTo(editedDay, true), 500)
    return () => clearTimeout(timer)
  }, [editedDay])

  const joinRunning = () => (running?.meeting ? joinMeeting(running.meeting.url) : void toaster(t.noMeeting))
  const quit = () => (state.atRisk ? void toaster(t.notQuit) : shell?.quit?.())

  const step = (by: number) => look({ day: view === "month" ? addMonths(day, by) : addDays(day, by * { day: 1, days: Number(count), week: 7, two: 14, agenda: 7 }[view]) })
  const showDays = (next: number) => look(next === 1 ? { view: "day" } : { view: "days", count: next })
  /** One day on, whatever the view. A week that no longer starts on its first day is a number of days. */
  const shift = (by: number) => {
    if (view === "month" || view === "two") return
    look({ day: addDays(from, by), ...(view === "week" && { view: "days", count: days }) })
  }
  const showDay = (next: string) => look({ day: next, view: "day" })

  const title = area === "settings" ? t.settings : area === "bookings" ? w.area : area === "connect" ? t.assistantsName : format(day, { month: "long", year: "numeric" })
  useEffect(() => {
    document.title = `${title} · ${t.app}`
  }, [title])

  const keys = useRef<(event: KeyboardEvent) => void>(undefined)
  keys.current = (event) => {
    const target = event.target as Element
    const command = event.ctrlKey || event.metaKey ? event.key.toLowerCase() : undefined
    if (command === "q" && shell?.quit) {
      event.preventDefault()
      return quit()
    }
    if (gate || arriving || askSignOut || askDelete) return
    if (command && ["k", "f", ","].includes(command) && !editor && !question && !deciding) {
      event.preventDefault()
      return command === "," ? go("settings") : setDialog("palette")
    }
    const focused = target.closest<HTMLElement>("[data-key]")?.dataset.key
    if (event.defaultPrevented || editor || question || target.closest("input, textarea, [role=spinbutton], [role=dialog], [role=listbox], [role=grid], [role=menu]")) return
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z" && !event.shiftKey) {
      event.preventDefault()
      return undo()
    }
    if (area === "calendar" && command && ["c", "v", "d"].includes(command)) {
      // The event under the pointer counts too, so copying needs no click that would open it.
      const key = focused ?? keyAt(pointer.x, pointer.y)
      if (command === "v" ? !clipboard : !key || getSelection()?.toString()) return
      event.preventDefault()
      return command === "v" ? paste() : command === "c" ? copy(key!) : duplicate(key!)
    }
    if (area === "calendar" && command && /^[1-9]$/.test(command)) {
      event.preventDefault()
      return showDays(Number(command))
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return
    if (event.shiftKey && area === "calendar" && (event.key === "ArrowLeft" || event.key === "ArrowRight")) return shift(event.key === "ArrowLeft" ? -1 : 1)
    if (focused && (event.key === "Delete" || event.key === "Backspace")) return void remove(focused)
    if (area === "calendar" && /^[0-9]$/.test(event.key)) return showSet(Number(event.key))
    if (route.area === "bookings" && route.item) return
    const actions: Record<string, () => void> = {
      n: inCalendar(createNow), j: joinRunning, u: toggleTasks, g: () => go("calendar"),
      "?": () => configure("keys"),
      b: () => go("bookings"),
      ...(area === "calendar"
        ? { h: () => look({ day: today }), t: () => look({ view: "day" }), w: () => look({ view: "week" }), m: () => look({ view: "month" }), a: () => look({ view: "agenda" }), x: () => look({ view: "two" }), "+": () => setSettings({ hour: zoom(settings.hour, 1) }), "-": () => setSettings({ hour: zoom(settings.hour, -1) }), ArrowLeft: () => step(-1), ArrowRight: () => step(1) }
        : { Escape: () => go("calendar") }),
    }
    const action = actions[event.key]
    if (!action) return
    event.preventDefault()
    action()
  }
  useEffect(() => {
    const listener = (event: KeyboardEvent) => keys.current?.(event)
    window.addEventListener("keydown", listener)
    return () => window.removeEventListener("keydown", listener)
  }, [])

  const hover = useRef<ReturnType<typeof setTimeout>>(undefined)
  const later = (key: string | undefined, delay: number) => {
    clearTimeout(hover.current)
    hover.current = setTimeout(() => setPreview(key), delay)
  }
  const rest = (event: PointerEvent) => {
    const key = (event.target as Element).closest<HTMLElement>("[data-key]")?.dataset.key
    clearTimeout(hover.current)
    if (!settings.preview || editor || question || event.buttons !== 0 || event.pointerType !== "mouse" || key === preview) return
    // An open card moves on to the next event. The short wait lets the pointer cross a gap or another event on its way to the card.
    if (key) later(key, preview ? 120 : 500)
    else if (preview) later(undefined, 250)
  }
  function calm() {
    clearTimeout(hover.current)
    setPreview(undefined)
  }

  // Stays filled while the popover fades out.
  const shownEditor = useRef<EditorState>(undefined)
  if (editor) shownEditor.current = editor
  const editorKey = shownEditor.current?.key ?? ""
  const editorAnchor = useMemo(() => anchorTo(editorKey), [editorKey, opened])
  const previewed = preview ? occurrences.find((o) => idOf(o) === preview) : undefined
  const shownPreview = useRef<Occurrence>(undefined)
  if (previewed) shownPreview.current = previewed
  const card = shownPreview.current
  const cardKey = card ? idOf(card) : ""
  const cardAnchor = useMemo(() => anchorTo(cardKey), [cardKey, preview === undefined])
  const repeatsOf = (o: Occurrence, original: string) => {
    const event = state.events.get(o.eventId)
    return event?.rule ? describeRule(event.rule, dayOf(original), zoneOf(event.when)) : undefined
  }
  const elsewhere = (o: Occurrence) => {
    const when = state.events.get(o.eventId)?.when
    if (o.allDay || when?.kind !== "timed" || when.tz === viewTz()) return
    const there = ownWhen(o, state.events.get(o.eventId)!)
    return t.elsewhere(describeTime({ ...there, allDay: false }), cityOf(when.tz))
  }
  const cardOf = (o: Occurrence) => ({
    event: o, elsewhere: elsewhere(o), repeats: o.original ? repeatsOf(o, o.original) : undefined, calendar: calendarOf(o.calendarId),
    fixed: fixedOf(eventOf(o.eventId)) as Fixed | undefined, organizer: state.events.get(o.eventId)?.organizer,
  })
  const sheetEvent = sheet ? occurrences.find((o) => idOf(o) === sheet) : undefined
  const shownSheet = useRef<Occurrence>(undefined)
  if (sheetEvent) shownSheet.current = sheetEvent
  /** What opens next needs the focus the sheet gives back first. */
  const leaveSheet = (next: (key: string) => void) => {
    const key = sheet
    setSheet(undefined)
    if (key) setTimeout(() => next(key))
  }
  const shownFixed = fixedOf(shownEditor.current?.event)
  // The answer changes while the details are open.
  const live = saved.occurrences.find((o) => keyOf(o) === editorKey)
  const shownOccurrence = shownFixed && shownEditor.current && (live ?? { ...occurrenceOf(shownEditor.current.initial), eventId: shownEditor.current.event!.id, original: shownEditor.current.original })
  const editing = useRef(editor)
  editing.current = editor
  const close = useCallback((next: boolean, reason: string, cancel: () => void) => {
    // A typed address counts, also when the click beside the editor comes first.
    const typing = document.activeElement
    if (!next && typing instanceof HTMLElement && typing.matches("[data-commit]") && reason !== "escape-key" && reason !== "window-blur") flushSync(() => typing.blur())
    const editor = editing.current
    if (next || !editor) return
    // Looking something up in another window or changing the date must not end the edit.
    if (reason === "window-blur" || reason === "anchor-hidden" || question) return cancel()
    const untouched = JSON.stringify(editor.edit) === JSON.stringify(editor.initial)
    const unread = document.querySelector<HTMLInputElement>("[data-commit]")?.value.trim()
    if (reason !== "escape-key" && unread) return cancel()
    const homeless = editor.edit.guests.length > 0 && !state.calendars.get(editor.edit.calendarId)?.connection
    if (reason !== "escape-key" && !untouched && (endsBeforeStart(editor.edit) || homeless)) return cancel()
    if (reason === "escape-key" || untouched) setEditor(undefined)
    const done = reason === "escape-key" || untouched ? new Promise<boolean>((resolve) => setTimeout(() => resolve(true))) : save(editor)
    closing.current = done
    void done.finally(() => closing.current === done && (closing.current = undefined))
  }, [editor, question, saved, state.calendars])

  const control = t.controlKey
  /** What the right click hit: an event or a place in the grid. */
  const swipe = useSwipe(step)
  const [hit, setHit] = useState<{ key?: string; cell?: ReturnType<typeof cellAt> }>({})
  const aim = (event: MouseEvent) => {
    const key = (event.target as Element).closest<HTMLElement>("[data-key]")?.dataset.key
    setHit({ key, cell: key ? undefined : cellAt(event.clientX, event.clientY) })
  }
  const target = known(hit.key)
  const targetFixed = fixedOf(target?.event)
  const task = target && isTask(target.event) ? target.event : undefined
  const entries: MenuEntry[] = target
    ? [
        ...(task ? [{ id: "done", label: task.task.done ? t.reopen : t.finish, icon: "tasks" as const, run: () => setDone(task, !task.task.done) }, { id: "unplan", label: t.unplan, icon: "undo" as const, run: () => unplan(task) }, "line" as const] : []),
        { id: "edit", label: targetFixed ? t.details : t.edit, icon: targetFixed ? "notes" : "edit", run: () => open(hit.key!) },
        ...(target.o.meeting ? [{ id: "join", label: t.join, icon: "video" as const, run: () => joinMeeting(target.o.meeting!.url) }] : []),
        { id: "copy", label: t.copy, icon: "copy", keys: `${control} C`, run: () => copy(hit.key!) },
        { id: "duplicate", label: t.duplicate, icon: "plus", keys: `${control} D`, run: () => duplicate(hit.key!) },
        ...(targetFixed === "invitation" ? [
        "line" as const,
        ...(target.o.answer ? (["accepted", "tentative", "declined"] as const).filter((answer) => answer !== target.o.answer).map((answer) => ({ id: answer, label: t.respond[answer], icon: ({ accepted: "check", tentative: "question", declined: "close" } as const)[answer], run: () => void respond(hit.key!, answer) })) : []),
        { id: "delete", label: t.delete, icon: "trash" as const, danger: true, keys: t.deleteKey, run: () => void remove(hit.key!) },
        ] : []),
        ...(targetFixed ? [] : [
        "line" as const,
        { id: "free", label: target.o.free ? t.makeBusy : t.makeFree, icon: "clock" as const, run: () => void mark(hit.key!, { free: !target.o.free }) },
        { id: "private", label: target.o.private ? t.makeNormal : t.makePrivate, icon: "lock" as const, run: () => void mark(hit.key!, { private: !target.o.private }) },
        "line" as const,
        { id: "delete", label: t.delete, icon: "trash" as const, danger: true, keys: t.deleteKey, run: () => void remove(hit.key!) },
        ]),
      ]
    : [
        { id: "new", label: t.newEventTitle, icon: "plus", keys: "N", run: () => (hit.cell ? createAt(hit.cell) : createNow()) },
        ...(clipboard ? [{ id: "paste", label: t.paste, icon: "paste" as const, keys: `${control} V`, run: () => paste(hit.cell) }] : []),
      ]
  const actions: Action[] = [
    { id: "new", label: t.newEventTitle, icon: "plus", keys: "N", run: inCalendar(createNow) },
    ...(running ? [{ id: "join", label: t.joinNamed(running.title || t.untitled), icon: "video" as const, keys: "J", run: joinRunning }] : []),
    { id: "today", label: t.today, icon: "calendar", keys: "H", run: inCalendar(() => look({ day: today })) },
    ...(["day", "week", "two", "month", "agenda"] as const).map((name) => ({ id: name, label: `${t.view}: ${t[name]}`, icon: "calendar" as const, keys: { day: "T", week: "W", two: "X", month: "M", agenda: "A" }[name], run: inCalendar(() => look({ view: name })) })),
    { id: "days", label: `${t.view}: ${t.days(3)}`, icon: "calendar", keys: `${control} 3`, run: inCalendar(() => showDays(3)) },
    { id: "weekends", label: settings.weekends ? t.hideWeekends : t.showWeekends, icon: "calendar", run: inCalendar(() => setSettings({ weekends: !settings.weekends })) },
    ...(state.canUndo ? [{ id: "undo", label: t.undo, icon: "undo" as const, keys: `${control} Z`, run: undo }] : []),
    { id: "tasks", label: t.toggleTasks, icon: "tasks", keys: "U", run: toggleTasks },
    { id: "sidebar", label: t.toggleSidebar, icon: "sidebar", run: inCalendar(() => (phone ? setDrawer(true) : setSidebar(sidebar === "open" ? "closed" : "open"))) },
    { id: "settings", label: t.settings, icon: "settings", keys: `${control} ,`, run: () => go("settings") },
    ...(shell?.quit ? [{ id: "quit", label: t.quit, icon: "quit" as const, keys: `${control} Q`, run: quit }] : []),
  ]

  const saveCalendar = (calendar: Calendar) => {
    const known = state.calendars.get(calendar.id)
    act({ calendars: { upsert: [calendar] } }, !known ? t.calendarCreated : known.visible === calendar.visible ? t.calendarChanged : undefined)
  }
  function showSet(set: number) {
    if (!calendars.some((calendar) => inSet(calendar, set))) return void toaster(t.emptySet(set))
    const changed = calendars.filter((calendar) => calendar.visible !== inSet(calendar, set))
    if (changed.length) act({ calendars: { upsert: changed.map((calendar) => ({ ...calendar, visible: !calendar.visible })) } })
  }
  const deleteCalendar = async (calendar: Calendar) => {
    const held = () => [...store.get().events.values()].filter((event) => event.calendarId === calendar.id).length
    if (!(await askDeletion(t.deleteCalendar, t.deleteCalendarText(calendar.name, held())))) return
    const count = held()
    act({ calendars: { delete: [calendar.id] } }, t.calendarDeleted(count))
  }

  if (gate === "leaving") return <main className="h-full bg-side" />
  if (gate === "deleting") return <Deleting />
  // Whoever is signed out would see an empty calendar for a moment.
  if (shell?.account && !loaded) return <main className="h-full bg-side" aria-busy />
  if (gate === "other") return <OtherAccount count={state.waiting + state.issues.length} signIn={signIn} onDiscard={() => store.discard()} />
  if (direct) return <main className="h-full bg-side" aria-busy />
  if (gate) return <SignIn signIn={signIn} notice={notice} />

  const calls = callsWith(state.connections, writable)
  const toasts = (
    <ToastRegion toaster={toaster} className="fixed bottom-4 left-16 z-50 w-max phone:right-3 phone:bottom-[calc(8.75rem+env(safe-area-inset-bottom))] phone:left-3 phone:w-auto">
      {() => (
        <Toast className="flex w-max max-w-full items-center gap-3 rounded-[10px] bg-ink py-1.5 pr-1.5 pl-4 text-paper shadow-pop transition-opacity data-ending-style:opacity-0 data-starting-style:opacity-0">
          <ToastTitle className="py-1.5 pr-2.5" />
          <ToastAction className="h-7.5 rounded-[7px] px-2.5 font-semibold hover:bg-paper/15 focus-visible:outline-paper" />
        </Toast>
      )}
    </ToastRegion>
  )
  if (area === "connect") return <><Connect store={store} ready={state.status === "ready"} offline={state.status === "offline"} email={user?.email ?? undefined} onHome={() => navigate({ area: "calendar" }, true)} />{toasts}</>
  if (arriving) return (
    <>
      <Welcome
        step={arriving} state={state} store={store} grants={shell?.grants} from={route.area === "settings" ? route.integration : undefined} name={user?.name ?? undefined}
        events={<NewEvents settings={settings} state={state} calls={calls} writable={writable} home={homeOf()} onChange={setSettings} />}
        onStep={setWelcome} onMessage={(text) => toaster(text)}
        onDone={(to) => {
          setWelcome("done")
          navigate(to === "offer" ? { area: "bookings", tab: "offers", item: "new" } : { area: "calendar" }, true)
        }}
      />
      {toasts}
    </>
  )

  const news = away || state.issues.length > 0 || saved.failed.length > 0
  const status = (
    <div role="status" className="ml-2 flex min-w-0 phone:ml-0 flex-1 items-center gap-1.5">
      {(away || (state.atRisk && state.issues.length > 0)) && (
        <span className={`truncate rounded-[7px] px-2.5 py-1.5 ${state.atRisk ? "text-danger" : "bg-side text-mute"}`}>
          {[state.status === "offline" && t.offline, state.status === "signedOut" && t.signedOut, state.atRisk ? t.notKept : state.waiting > 0 && t.waiting(state.waiting)].filter(Boolean).join(" · ")}
        </span>
      )}
      {state.status === "signedOut" && signIn && <SignInButton signIn={signIn} />}
      {state.issues.length > 0 && <button type="button" onClick={() => setDeciding(true)} className="button min-w-0 bg-side text-accent"><span className="truncate">{t.issues(state.issues.length)}</span></button>}
      {saved.failed.length > 0 && <span className="truncate text-mute">{t.unreadable(saved.failed.length)}</span>}
    </div>
  )
  const joinButton = running?.meeting && (
    <button type="button" onClick={joinRunning} aria-label={t.joinNamed(running.title || t.untitled)} title={t.joinNamed(running.title || t.untitled)} className="button max-w-56 min-w-0 shrink-0 bg-side">
      <Sign name={signOfService(running.meeting.service)} /><span className="hidden @min-[52rem]:inline @5xl:hidden">{t.join}</span><span className="hidden truncate @5xl:inline">{t.joinNamed(running.title || t.untitled)}</span>
    </button>
  )
  /** Beside the calendar, or over it on a phone. */
  const beside = (sidebar: ReactNode) => (phone ? <SideDrawer open={drawer} onClose={() => setDrawer(false)}>{sidebar}</SideDrawer> : sidebar)

  return (
    <div className="flex h-full phone:flex-col">
      {!phone && <Rail area={area} requests={state.requests} tasks={area === "calendar" && tasks === "open"} onTasks={toggleTasks} onArea={go} onSearch={() => setDialog("palette")}>
        {shell?.account && (
          <AccountMenu
            user={user} signedOut={signedOut} onSignIn={signIn?.start} onSignOut={() => setAskSignOut(true)}
            onSettings={() => {
              configure("account")
            }}
          />
        )}
      </Rail>}
      <SignOutDialog open={askSignOut} unsent={state.waiting + state.issues.length} onOpenChange={setAskSignOut} onSignOut={() => void signOut()} />
      <DeleteAccountDialog
        open={askDelete} copiesLeft={copiesLeft} calendars={state.calendars.size} events={state.events.size} connected={state.connections.length > 0} onOpenChange={setAskDelete}
        onExport={shell?.exports && (async () => (await saveExport()).text)} onDelete={() => void deleteAccount()}
      />
      {state.status === "ready" && keptInvitation() && <JoinTeam store={store} name={user?.name ?? undefined} email={user?.email ?? undefined} onMessage={(text) => void toaster(text)} onJoined={(id) => {
        navigate({ area: "bookings", team: id, tab: "people" })
        toaster(w.team.joined)
      }} />}
      {route.area === "bookings" && (
        <BookingArea
          key={state.owner} state={state} home={homeOf()?.id} store={store} route={route} name={user?.name ?? undefined}
          onPlan={() => configure("plan")} onRoute={(to, done) => navigate({ area: "bookings", ...to }, done, done)} onMessage={(text) => void toaster(text)} confirm={askDeletion}
          onSave={shell?.exports && (async (folder, files) => {
            const saved = await shell.exports!.save(folder, files).then(() => true, () => false)
            toaster(saved ? t.exported(0) : t.exportFailed, saved ? shell.exports!.show && { action: { label: t.openFolder, onAction: shell.exports!.show } } : undefined)
          })}
        />
      )}
      {route.area === "settings" && <Preferences settings={settings} hasShell={shell?.plan !== undefined} updates={updates} account={shell?.account && <AccountSettings user={user} signedOut={signedOut} signIn={signIn} online={state.status === "ready"} onExport={shell.exports && calendars.length > 0 ? () => void exportData() : undefined} onSignOut={() => setAskSignOut(true)} onDelete={() => {
        setCopiesLeft(false)
        setAskDelete(true)
      }} />} integrations={<Integrations state={state} store={store} grants={shell?.grants} open={route.area === "settings" ? route.integration : undefined} onOpen={(id) => configure("integrations", id)} onMessage={(text) => toaster(text)} />} events={<CalendarSettings settings={settings} state={state} store={store} calls={calls} writable={writable} home={homeOf()} onChange={setSettings} onOpen={(id) => configure("integrations", id)} onMessage={(text) => toaster(text)} />} mirrors={<Mirrors state={state} store={store} onConnect={() => configure("integrations")} included={included} onPlan={() => configure("plan")} onMessage={(text) => toaster(text)} />} plan={included && <PlanSettings included={included}><PlanEnd included={included} state={state} store={store} onChange={setChosen} onMessage={(text) => toaster(text)} /><Billing store={store} covered={included.plan === "team"} email={user?.email ?? undefined} onChange={() => setBilled((n) => n + 1)} onMessage={(text) => toaster(text)} /></PlanSettings>} section={(route.section === "account" && !shell?.account) || (route.section === "plan" && !included) ? "general" : route.section} onSection={configure} onChange={setSettings} />}
      {area === "calendar" && (phone || sidebar === "open") && beside(
        <Sidebar
          day={day}
          days={view === "month" || view === "agenda" ? [] : Array.from({ length: days }, (_, i) => addDays(from, i))}
          calendars={calendars}
          connections={state.connections}
          invitations={invitations}
          onInvitation={(o) => reveal(keyOf(o))}
          empty={state.status === "ready" && state.events.size === 0}
          holidays={[...holidays.calendars.values()]}
          onHolidays={({ id }) => {
            const country = id.slice(-2)
            const { hiddenHolidays: hidden } = settings
            setSettings({ hiddenHolidays: hidden.includes(country) ? hidden.filter((other) => other !== country) : [...hidden, country] })
          }}
          onPlace={() => {
            configure("place")
          }}
          onDay={(day) => look({ day })}
          onSet={showSet}
          onSave={saveCalendar}
          onDelete={(calendar) => void deleteCalendar(calendar)}
          onConnections={(id) => {
            configure("integrations", id)
          }}
        />
      )}
      {area === "calendar" && !(phone && tasks === "open") && <main className="relative flex min-w-0 flex-1 flex-col phone:min-h-0">
        {phone ? (
          <PhoneHeader title={format(day, { month: "long", ...(day.slice(0, 4) !== today.slice(0, 4) && { year: "numeric" }) })} view={view} count={Number(count)} today={Number(today.slice(8))} onMenu={() => setDrawer(true)} onToday={() => look({ day: today })} onView={(view) => look({ view })}>
            {(news || running?.meeting) && <div className="flex items-center gap-1.5 px-1">{status}{joinButton}</div>}
          </PhoneHeader>
        ) : <header className="@container"><div className="flex items-center gap-2 px-3 py-3">
          <button type="button" aria-label={t.sidebar} aria-expanded={sidebar === "open"} onClick={() => setSidebar(sidebar === "open" ? "closed" : "open")} className="icon-button"><Icon name="sidebar" /></button>
          <h1 className="text-xl font-semibold tracking-tight whitespace-nowrap">
            {format(day, { month: "long" })} <span className="hidden font-normal text-mute @2xl:inline">{day.slice(0, 4)}</span>
          </h1>
          {view !== "month" && view !== "agenda" && <span className={`ml-1 whitespace-nowrap text-mute ${view === "week" ? "hidden @min-[52rem]:inline" : "hidden @5xl:inline"}`}>{t.weekNumber(isoWeek(addDays(from, view === "week" && firstDay === 7 ? 1 : 0)))}</span>}
          {/* In the header, so the grid never moves when the connection comes and goes. */}
          {status}
          {joinButton}
          <button type="button" aria-label={t.previous} onClick={() => step(-1)} className="icon-button"><Icon name="left" /></button>
          <button type="button" onClick={() => look({ day: today })} className={`button hidden ${view === "two" || view === "days" ? "@3xl:flex" : "@xl:flex"}`}>{t.today}</button>
          <button type="button" aria-label={t.next} onClick={() => step(1)} className="icon-button"><Icon name="right" /></button>
          <SegmentedControl aria-label={t.view} value={view} onValueChange={(next) => next && look({ view: next as View })} className="flex shrink-0 gap-0.5 rounded-[9px] bg-hover p-0.5 @5xl:mx-1">
            {/* Two weeks and a number of days have keys. They only show up here while they are on. */}
            {([...(view === "two" || view === "days" ? [view] : []), "day", "week", "month", "agenda"] as const).map((name) => (
              <SegmentedControlItem key={name} value={name} className="h-6.5 cursor-pointer rounded-[7px] px-1.5 font-medium whitespace-nowrap text-mute @3xl:px-2 @5xl:px-3 data-checked:bg-raised data-checked:text-ink data-checked:shadow-sm">{name === "days" ? t.days(Number(count)) : t[name]}</SegmentedControlItem>
            ))}
          </SegmentedControl>
          <button type="button" onClick={createNow} aria-label={t.newEvent} className="button primary shrink-0 px-2 @min-[52rem]:pr-3"><Icon name="plus" /> <span className="hidden @min-[52rem]:inline">{t.newEvent}</span></button>
        </div></header>}
        <EventMenu
          entries={entries}
          color={target && !isHoliday(target.event.calendarId) ? { value: target.o.color, onChange: (color) => void mark(hit.key!, { color }) } : undefined}
          onOpen={(event) => {
            calm()
            aim(event)
          }}
          onClickCapture={(event) => {
            const el = event.target as Element
            // The month is too small to hit an event in, so a tap leads to the day.
            const cell = phone && (view === "month" || view === "two") && cellAt(event.clientX, event.clientY)
            if (cell) {
              event.stopPropagation()
              return showDay(addDays(from, cell.day))
            }
            const found = el.closest("[data-tick]") && known(el.closest<HTMLElement>("[data-key]")?.dataset.key)
            if (!found || !isTask(found.event)) return
            event.stopPropagation()
            setDone(found.event, !found.event.task.done)
          }}
          className="flex min-h-0 flex-1 flex-col phone:select-none" {...(phone && view !== "agenda" && swipe)} onPointerOver={rest} onPointerLeave={() => later(undefined, 250)} onPointerDown={(event) => {
            calm()
            // A long press opens the menu too, and not every browser says so with an event of its own.
            if (event.pointerType === "touch") aim(event)
          }} onWheel={calm} aria-busy={state.status === "loading"}
        >
          {view === "agenda" ? (
            <Agenda from={from} items={items} places={places} now={now} open={editor?.key} onOpen={show} onDay={showDay} onMore={() => setAgenda({ day, days: days + 30 })} />
          ) : !isHours ? (
            <MonthGrid
              from={from} weeks={days / 7} columns={columns} month={view === "two" ? "" : day.slice(0, 7)} items={items} now={now} open={editor?.key} onOpen={show} onDay={showDay}
              onMove={(key, by, copying) => {
                const item = items[key]
                // One day on from Friday is Monday when weekends are hidden.
                if (item && Math.abs(by) === 1 && isHidden(addDays(from, item.day + by)) && !isHidden(addDays(from, item.day))) by *= 3
                if (item) void move(key, toWhen({ ...item, day: item.day + by }, from, viewTz()), copying)
              }}
              onCreate={(first, count) => create({ kind: "allDay", start: addDays(from, first), end: addDays(from, first + count) })}
            />
          ) : (
            <TimeGrid
              hour={settings.hour} zones={phone ? NO_ZONES : settings.zones} onZoom={(steps) => setSettings({ hour: zoom(settings.hour, steps) })}
              from={from} columns={days} items={items} now={now} open={editor?.key} onOpen={show} onDay={showDay}
              onMove={(item, copying) => void move(item.id, toWhen(item, from, viewTz()), copying)}
              onCreate={(range) => create(toWhen(range, from, viewTz()))}
            />
          )}
        </EventMenu>
        {phone && <button type="button" aria-label={t.newEvent} onClick={createNow} className="absolute right-4 bottom-4 grid size-14 place-items-center rounded-2xl bg-ink text-paper shadow-pop [&_svg]:size-6"><Icon name="plus" /></button>}
      </main>}
      {area === "calendar" && tasks === "open" && (
        <Tasks events={visible} calendars={state.calendars} now={now} onAdd={addTask} open={openTask} onOpen={setOpenTask} onSave={(id, change) => saveTask(id, change, t.taskChanged)} onDone={setDone} onDelete={removeTask} onPlan={plan} onClose={() => setTasks("closed")} />
      )}

      <Popover presentation={phone ? "sheet" : "popover"} open={editor !== undefined} onOpenChange={(next, details) => close(next, details.reason, details.cancel)}>
        <PopoverContent anchor={editorAnchor} side="right" align="start" sideOffset={8} collisionPadding={12} finalFocus={() => find(shownEditor.current?.key ?? "")} aria-label={shownFixed && t.details} className={phone ? "sheet h-[calc(100dvh-1.5rem)] overflow-y-auto px-4 pb-[calc(1rem+env(safe-area-inset-bottom))]" : `popup max-h-[calc(100vh-24px)] overflow-y-auto ${shownFixed ? "w-100" : "w-96 p-4"}`}>
          {shownEditor.current && shownFixed && (
            <EventCard
              event={shownOccurrence!} fixed={shownFixed} elsewhere={elsewhere(shownOccurrence!)} calendar={calendarOf(shownOccurrence!.calendarId)}
              repeats={shownOccurrence!.original ? repeatsOf(shownOccurrence!, shownOccurrence!.original) : undefined} organizer={shownEditor.current.event?.organizer} onAnswer={(answer) => editor && void respond(editor.key, answer)} onEdit={() => {}} onDelete={() => editor && void remove(editor.key)}
            />
          )}
          {shownEditor.current && !shownFixed && (
            <Editor
              key={shownEditor.current.key + JSON.stringify(shownEditor.current.initial)}
              edit={shownEditor.current.edit}
              original={shownEditor.current.original}
              isNew={shownEditor.current.key === NEW}
              calendars={shownEditor.current.edit.task ? own : writable}
              connections={state.connections}
              contacts={contacts}
              announced={shownEditor.current.event !== undefined && invited(shownEditor.current.event) > 0}
              defaults={(id, allDay) => defaultReminders(state.calendars.get(id), settings, allDay)}
              error={shownEditor.current.error}
              onChange={(edit) => editor && setEditor({ ...editor, edit, error: undefined })}
              onSave={() => editor && void save(editor)}
              onCancel={() => setEditor(undefined)}
              onDelete={() => editor && void remove(editor.key)}
            />
          )}
        </PopoverContent>
      </Popover>

      <HoverCard open={previewed !== undefined} onOpenChange={(next) => !next && setPreview(undefined)}>
        <HoverCardContent
          anchor={cardAnchor} side="right" align="start" sideOffset={8} collisionPadding={12} aria-label={t.previewSetting}
          onPointerEnter={() => clearTimeout(hover.current)} onPointerLeave={() => later(undefined, 250)} className="popup w-100"
        >
          {card && (
            <EventCard
              {...cardOf(card)}
              onAnswer={(answer) => void respond(cardKey, answer)}
              onPropose={canPropose(card) ? () => {
                calm()
                setProposing(card)
              } : undefined}
              onEdit={() => open(cardKey)}
              onDelete={() => {
                calm()
                void remove(cardKey)
              }}
            />
          )}
        </HoverCardContent>
      </HoverCard>

      {phone && (
        <EventSheet open={sheetEvent !== undefined} onClose={() => setSheet(undefined)}>
          {shownSheet.current && (
            <div className={fixedOf(eventOf(shownSheet.current.eventId)) && fixedOf(eventOf(shownSheet.current.eventId)) !== "invitation" ? "pt-9" : ""}>
              <EventCard {...cardOf(shownSheet.current)} onAnswer={(answer) => void respond(idOf(shownSheet.current!), answer)} onPropose={canPropose(shownSheet.current) ? () => {
                const asked = shownSheet.current
                leaveSheet(() => setProposing(asked))
              } : undefined} onEdit={() => leaveSheet(open)} onDelete={() => leaveSheet((key) => void remove(key))} />
            </div>
          )}
        </EventSheet>
      )}

      <Palette open={dialog === "palette"} actions={actions} events={visible} calendars={state.calendars} now={now} onClose={() => setDialog(undefined)} onShow={(o) => reveal(keyOf(o))} onAdd={addQuick} onAddTask={addTask} onShowTask={showTask} />

      <ProposeDialog asked={proposing && { event: proposing, organizer: state.events.get(proposing.eventId)?.organizer ?? null }} onClose={() => setProposing(undefined)} onSend={(time) => propose(proposing!, time)} />

      <Issues
        open={deciding}
        issue={state.issues[0]}
        state={state}
        onClose={() => setDeciding(false)}
        onResolve={(id, choice) => {
          if (state.issues.length === 1) setDeciding(false)
          toaster.dismiss()
          store.resolve(id, choice)
        }}
      />

      <AlertDialog open={question !== undefined} onOpenChange={(next) => !next && question?.answer()}>
        <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
        <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-80 p-5">
          <AlertDialogTitle className="text-[15px] font-semibold">{question?.title}</AlertDialogTitle>
          <AlertDialogDescription className="mt-1 mb-4 text-mute">{question?.text}</AlertDialogDescription>
          <div className="flex flex-col gap-1.5">
            {question?.choices.map(({ value, label, primary }) => (
              <button key={value} type="button" onClick={() => question.answer(value)} className={`button h-9 justify-center ${primary ? "primary" : "bg-side"}`}>{label}</button>
            ))}
            <AlertDialogClose className="button h-9 justify-center">{t.cancel}</AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>

      {phone && <PhoneNav area={area} tasks={tasks === "open"} requests={state.requests} onArea={go} onTasks={() => {
        look({})
        setTasks("open")
      }} onSearch={() => setDialog("palette")} />}
      <div className="fixed bottom-4 left-18 z-20 flex w-80 flex-col gap-2 phone:right-3 phone:bottom-[calc(4.75rem+env(safe-area-inset-bottom))] phone:left-3 phone:w-auto">
        <UpdateNotice updates={updates} onInstall={() => (state.atRisk ? void toaster(t.notQuit) : updates!.install())} />
        {!(route.area === "settings" && route.section === "plan") && <PlanNotice included={included} onOpen={() => configure("plan")} />}
      </div>
      {toasts}
    </div>
  )
}
