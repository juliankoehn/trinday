import type { Reminder } from "./core"
import { formatTime, t } from "./i18n"
import { describeTime } from "./grid/label"
import { dayOf } from "./dates"
import { keyOf } from "./grid/item"

/** `kept` is false when the sign-in ends with the app. */
export type Account = { id: string | null; name: string | null; email: string | null; kept: boolean }
export type SignInFailure = "cancelled" | "denied" | "timeout" | "unavailable" | "failed"
export type Accounts = {
  current(): Promise<Account | null>
  /** A data URL. */
  picture(): Promise<string | null>
  /** Waits for the browser. Rejects with a `SignInFailure`. */
  signIn(): Promise<Account>
  cancel(): void
  /** With `gone` it always works, because the account does not exist any more. */
  signOut(gone?: boolean): Promise<void>
}

export type ExportFile = { name: string; text: string }

/** What only the desktop window can do. */
export type Shell = {
  plan(reminders: Reminder[]): void
  background(on: boolean): void
  quit(): void
  account?: Accounts
  exports?: {
    /** Writes a new folder among the user's downloads. */
    save(folder: string, files: ExportFile[]): Promise<void>
    /** Opens the latest one. */
    show(): void
  }
  /** Calls back with the key of an event whose notification was clicked. */
  onShow(listener: (key: string) => void): () => void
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
  run("tray", { words: { title: t.title, open: t.openApp, quit: t.quit, stillRunning: t.stillRunning } })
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
    account: {
      current: () => tauri.core.invoke<Account | null>("account"),
      picture: () => tauri.core.invoke<string | null>("picture"),
      signIn: () => tauri.core.invoke<Account>("sign_in", { pages: { title: t.title, done: t.signInDone, cancelled: t.signInCancelled } }),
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
