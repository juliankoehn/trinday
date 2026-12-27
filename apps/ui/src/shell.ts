import { post } from "./api"
import type { Reminder } from "./core"
import { formatTime, t } from "./i18n"
import { describeTime } from "./grid/label"
import { dayOf } from "./dates"
import { keyOf } from "./grid/item"

/** `kept` is false when the sign-in ends with the app. */
export type Account = { id: string | null; name: string | null; email: string | null; kept: boolean }
export type SignInFailure = "cancelled" | "denied" | "timeout" | "unavailable" | "failed"
export type Accounts = {
  /** Signing in leaves this page instead of opening a browser. */
  leaves?: boolean
  /** Tells the other tabs that nothing may stay on this device. */
  tellTabs?(): void
  onTold?(listener: () => void): () => void
  current(): Promise<Account | null>
  /** A data URL. */
  picture(): Promise<string | null>
  /** Waits for the browser. Rejects with a `SignInFailure`. `direct`: nobody asked, so going back must not end up here. */
  signIn(direct?: boolean): Promise<Account>
  cancel(): void
  /** With `gone` it always works, because the account does not exist any more. */
  signOut(gone?: boolean): Promise<void>
}

export type Versions = { current: string; /** Fetched and can be installed. */ ready: string | null }
export type Updates = {
  /** Looks for a newer version and fetches it. Undefined where the app does not update itself. */
  fetch(): Promise<Versions | undefined>
  /** Starts the app anew. Rejects with "cancelled" when the user closed the window for the password. */
  install(): Promise<void>
}

/** Calendar accounts that are connected by signing in at the provider. */
export type Grants = {
  /** Goes on in the browser, on the website. */
  outside?: boolean
  /** Leads to the provider. In a browser it leaves this page. */
  begin(provider: string, workspace: string): Promise<unknown>
  /** Takes what the provider gave after the browser came back. */
  finish?(provider: string, workspace: string, tz: string): Promise<unknown>
}

export type ExportFile = { name: string; text: string }

/** What depends on where the app runs. The first three only exist in the desktop window. */
export type Shell = {
  plan?(reminders: Reminder[]): void
  background?(on: boolean): void
  quit?(): void
  updates?: Updates
  account?: Accounts
  grants?: Grants
  exports?: {
    /** Writes to the user's downloads, in a new folder if possible. */
    save(folder: string, files: ExportFile[]): Promise<void>
    /** Opens the latest folder. */
    show?(): void
  }
  /** Calls back with the key of an event whose notification was clicked. */
  onShow?(listener: (key: string) => void): () => void
}

type Tauri = {
  core: { invoke<T>(command: string, args?: object): Promise<T> }
  event: { listen(name: string, listener: (event: { payload: string }) => void): Promise<() => void> }
}
export const tauri = (globalThis as { __TAURI__?: Tauri }).__TAURI__

/** The part under the title of a notification. */
export function describeReminder(reminder: Reminder) {
  const { start, end, allDay, location, meeting } = reminder
  const sameDay = !allDay && dayOf(start) === dayOf(new Date(reminder.at).toLocaleDateString("sv"))
  const time = sameDay ? `${formatTime(start)}–${formatTime(end)}` : describeTime(reminder)
  return [time, location !== meeting?.url && location].filter(Boolean).join(" · ")
}

export function desktop(): Shell | undefined {
  if (!tauri) return
  const run = (command: string, args?: object) => void tauri.core.invoke(command, args).catch(() => {})
  run("tray", { words: { title: t.app, open: t.openApp, quit: t.quit, stillRunning: t.stillRunning } })
  return {
    plan: (reminders) =>
      run("plan", {
        reminders: reminders.map((reminder) => ({
          key: keyOf(reminder),
          at: Date.parse(reminder.at),
          endsAt: Date.parse(reminder.endsAt),
          title: reminder.title || t.untitled,
          body: describeReminder(reminder),
          join: reminder.meeting && { label: t.join, url: reminder.meeting.url },
        })),
      }),
    background: (on) => run("background", { on }),
    quit: () => run("quit"),
    updates: {
      fetch: async () => ((await tauri.core.invoke<boolean>("updates")) ? tauri.core.invoke<Versions>("fetch_update") : undefined),
      install: () => tauri.core.invoke<void>("install_update"),
    },
    account: {
      current: () => tauri.core.invoke<Account | null>("account"),
      picture: () => tauri.core.invoke<string | null>("picture"),
      signIn: () => tauri.core.invoke<Account>("sign_in", { pages: { title: t.app, done: t.signInDone, cancelled: t.signInCancelled } }),
      cancel: () => run("cancel_sign_in"),
      signOut: (gone = false) => tauri.core.invoke<void>("sign_out", { gone }),
    },
    grants: { outside: true, begin: (provider) => tauri.core.invoke("connect_calendar", { provider }) },
    exports: {
      save: (folder, files) => tauri.core.invoke<void>("export", { folder, files }),
      show: () => run("show_export"),
    },
    onShow(listener) {
      const listening = tauri.event.listen("show-event", ({ payload }) => listener(payload))
      return () => void listening.then((stop) => stop())
    },
  }
}

/** Who is signed in to our server in this browser. Fails when it cannot be reached. */
export async function webAccount(): Promise<Account | null> {
  const response = await fetch("/auth/account", { signal: AbortSignal.timeout(15_000) })
  if (response.status === 401) return null
  if (!response.ok) throw new Error("unavailable")
  return { ...(await response.json()), kept: true }
}

function download({ name, text }: ExportFile) {
  const url = URL.createObjectURL(new Blob([text]))
  Object.assign(document.createElement("a"), { href: url, download: name }).click()
  setTimeout(() => URL.revokeObjectURL(url), 60_000)
}

/** In a browser. The server keeps the sign-in, and this page never sees a token. */
/** The providers know these addresses as well. */
const grantPath = (provider: string) => `/auth/calendar/${provider === "microsoft365" ? "microsoft" : "google"}`

export function website(leave = (to: string, replace?: boolean) => (replace ? location.replace(to) : location.assign(to))): Shell {
  const tabs = new BroadcastChannel("signed-out")
  return {
    account: {
      leaves: true,
      tellTabs: () => tabs.postMessage(null),
      onTold(listener) {
        tabs.addEventListener("message", listener)
        return () => tabs.removeEventListener("message", listener)
      },
      current: webAccount,
      picture: async () => null,
      signIn: (direct = false) => {
        sessionStorage.setItem("back", location.pathname)
        // The request of a program with an AI is all in its address, and a link by mail opens in another tab.
        if (location.pathname === "/connect") localStorage.setItem("connecting", JSON.stringify({ to: location.pathname + location.search, until: Date.now() + 15 * 60_000 }))
        // The buttons of the website for new people lead to /?new.
        leave(new URLSearchParams(location.search).has("new") ? "/auth/sign-in?new" : "/auth/sign-in", direct)
        return new Promise(() => {})
      },
      cancel: () => {},
      async signOut(gone = false) {
        const response = await fetch("/auth/sign-out", { method: "POST", signal: AbortSignal.timeout(15_000) }).catch(() => undefined)
        // 401: nobody is signed in any more.
        if (!gone && !response?.ok && response?.status !== 401) throw new Error("unavailable")
      },
    },
    grants: {
      async begin(provider, workspace) {
        const { url } = await post<{ url: string }>(grantPath(provider), { workspace })
        leave(url)
      },
      finish: (provider, workspace, tz) => post(`${grantPath(provider)}/finish`, { workspace, tz }, 40_000),
    },
    exports: {
      async save(folder, files) {
        for (const file of files) {
          download({ ...file, name: `${folder} - ${file.name}` })
          // Browsers drop downloads that start at the same moment.
          await new Promise((resolve) => setTimeout(resolve, 150))
        }
      },
    },
  }
}

/** Where a program with an AI waits for an answer, once. */
function connecting(): string | undefined {
  const kept = localStorage.getItem("connecting")
  if (!kept || location.pathname !== "/") return
  localStorage.removeItem("connecting")
  const { to, until } = JSON.parse(kept) as { to: string; until: number }
  return Date.now() < until ? to : undefined
}

/** Why the sign-in did not work, when the browser just came back from it. Also goes back to the page it started from. */
export function returned(): string | undefined {
  const reason = new URLSearchParams(location.search).get("signIn")
  const back = connecting() ?? sessionStorage.getItem("back")
  sessionStorage.removeItem("back")
  if (location.pathname === "/") history.replaceState(null, "", back && /^\/(?!\/)/.test(back) ? back : "/")
  if (reason === null) return
  return t.signInFailures[reason as keyof typeof t.signInFailures] ?? t.signInFailures.failed
}

export type Granted = "finish" | "denied" | "failed"
let granted: Granted | undefined

/** What became of the way to a calendar provider, when the browser just came back from it. */
export function returnedGrant() {
  const reason = new URLSearchParams(location.search).get("connect")
  if (reason === null) return
  history.replaceState(null, "", location.pathname)
  granted = reason === "finish" || reason === "denied" ? reason : "failed"
}
export const isGranted = () => granted !== undefined
/** Tells it once. */
export function takeGrant() {
  const reason = granted
  granted = undefined
  return reason
}

/** The shell only opens addresses it recognises as a video call itself. */
export function joinMeeting(url: string) {
  if (tauri) void tauri.core.invoke("join", { url }).catch(() => {})
  else window.open(url, "_blank", "noopener,noreferrer")
}

/** What a map can look for. iCloud puts the name of a place on the first line and its address below. */
export function placeOf(location: string) {
  if (/https?:\/\//i.test(location)) return undefined
  const lines = location.split("\n").map((line) => line.trim()).filter(Boolean)
  return (lines.length > 1 ? lines.slice(1) : lines).join(", ") || undefined
}

/** Only this click tells the map service about the place. The shell builds the address itself. */
export function showOnMap(place: string) {
  if (tauri) void tauri.core.invoke("show_on_map", { place }).catch(() => {})
  else window.open(`https://www.openstreetmap.org/search?query=${encodeURIComponent(place)}`, "_blank", "noopener,noreferrer")
}

/** To a page of someone else, in place of this one. */
export const goTo = (url: string) => location.assign(url)

/** The payment service leads everyone back to the same page. Which team it was about is only known here. */
export const leaveToPay = (url: string, team?: string) => {
  if (team) sessionStorage.setItem("paying", team)
  else sessionStorage.removeItem("paying")
  goTo(url)
}
/** Call it before the address is read. */
export function returnedFromPaying() {
  if (location.pathname !== "/settings/plan" || !/^\?(paid|back)$/.test(location.search)) return
  const team = sessionStorage.getItem("paying")
  sessionStorage.removeItem("paying")
  if (team) history.replaceState(null, "", `/bookings/team/${encodeURIComponent(team)}/plan${location.search}`)
}

/** Paying happens in the browser. */
export function openPlan(team?: string) {
  if (tauri) void tauri.core.invoke("open_plan", { team }).catch(() => {})
}

/** Where people make a password for an app. */
export const APPLE = "account.apple.com"
/** The desktop app opens no links by itself, so its shell does it. */
export function openApple(event: { preventDefault: () => void }) {
  if (!tauri) return
  event.preventDefault()
  void tauri.core.invoke("open_apple").catch(() => {})
}
export function openPolicy(event: { preventDefault: () => void }, url: string) {
  if (!tauri) return
  event.preventDefault()
  void tauri.core.invoke("open_policy", { url }).catch(() => {})
}
