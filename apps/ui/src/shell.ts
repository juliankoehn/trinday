import type { Reminder } from "./core"
import { formatTime, t } from "./i18n"
import { describeTime } from "./grid/label"
import { dayOf } from "./dates"
import { keyOf } from "./grid/item"

/** What only the desktop window can do. */
export type Shell = {
  plan(reminders: Reminder[]): void
  background(on: boolean): void
  quit(): void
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
