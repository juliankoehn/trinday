import { useEffect, useState } from "react"

/** Belong to this device. */
export type Settings = {
  theme: "light" | "dark" | "system"
  preview: boolean
  notify: boolean
  background: boolean
  /** Minutes before a new event with a time; `null` for none. */
  remind: number | null
}
const DEFAULTS: Settings = { theme: "light", preview: true, notify: true, background: true, remind: 10 }

function load(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem("settings") ?? "{}") }
  } catch {
    return DEFAULTS
  }
}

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
