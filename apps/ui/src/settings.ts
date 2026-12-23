import { useEffect, useState } from "react"

/** Belong to this device. */
export type Settings = {
  theme: "light" | "dark" | "system"
  preview: boolean
  notify: boolean
  background: boolean
  /** Minutes before a new event with a time; `null` for none. */
  remind: number | null
  /** The same for a whole day. */
  remindAllDay: number | null
  /** Shown beside the own time. */
  zones: string[]
  weekends: boolean
  /** Height of an hour in pixels. */
  hour: number
}
const DEFAULTS: Settings = { theme: "light", preview: true, notify: true, background: true, remind: 10, remindAllDay: null, zones: [], weekends: true, hour: 54 }

function load(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem("settings") ?? "{}") }
  } catch {
    return DEFAULTS
  }
}

export const zoom = (hour: number, steps: number) => Math.round(Math.min(160, Math.max(28, hour * 1.12 ** steps)) * 10) / 10

export function useSettings() {
  const [settings, setSettings] = useState(load)
  useEffect(() => localStorage.setItem("settings", JSON.stringify(settings)), [settings])
  useEffect(() => {
    const system = matchMedia("(prefers-color-scheme: dark)")
    const show = () => {
      document.documentElement.dataset.theme = settings.theme === "system" ? (system.matches ? "dark" : "light") : settings.theme
    }
    show()
    system.addEventListener("change", show)
    return () => system.removeEventListener("change", show)
  }, [settings.theme])
  return [settings, (part: Partial<Settings>) => setSettings((now) => ({ ...now, ...part }))] as const
}
