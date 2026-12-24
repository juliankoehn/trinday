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
  /** Waits for the browser. Rejects with a `SignInFailure`. */
  signIn(): Promise<Account>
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

export type ExportFile = { name: string; text: string }

/** What depends on where the app runs. The first three only exist in the desktop window. */
export type Shell = {
  plan?(reminders: Reminder[]): void
  background?(on: boolean): void
  quit?(): void
  updates?: Updates
  account?: Accounts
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
export function website(leave = (to: string) => location.assign(to)): Shell {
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
      signIn: () => {
        sessionStorage.setItem("back", location.pathname)
        leave("/auth/sign-in")
        return new Promise(() => {})
      },
      cancel: () => {},
      async signOut(gone = false) {
        const response = await fetch("/auth/sign-out", { method: "POST", signal: AbortSignal.timeout(15_000) }).catch(() => undefined)
        // 401: nobody is signed in any more.
        if (!gone && !response?.ok && response?.status !== 401) throw new Error("unavailable")
      },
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

/** Why the sign-in did not work, when the browser just came back from it. Also goes back to the page it started from. */
export function returned(): string | undefined {
  const reason = new URLSearchParams(location.search).get("signIn")
  const back = sessionStorage.getItem("back")
  sessionStorage.removeItem("back")
  if (location.pathname === "/") history.replaceState(null, "", back && /^\/(?!\/)/.test(back) ? back : "/")
  if (reason === null) return
  return t.signInFailures[reason as keyof typeof t.signInFailures] ?? t.signInFailures.failed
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
