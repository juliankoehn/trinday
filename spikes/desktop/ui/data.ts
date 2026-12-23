import init, { expand_json } from "../../recur/pkg/recur.js"
import wasmUrl from "../../recur/pkg/recur_bg.wasm?url"
import type { Ev } from "./snap"
import type { Events } from "./week-grid"

const MONDAY = "2026-12-21"
const HUES = ["work", "priv", "fam", "ms"] as const
const TITLES = ["Standup", "Design-Review", "Klettern", "Zahnarzt", "Workshop", "Einkaufen", "Rechnungen", "Essen bei Oma"]

/** `series` rules with five occurrences each, expanded by the Rust core, plus `single` one-off events. */
export async function loadEvents(series: number, single: number): Promise<Events> {
  await init({ module_or_path: wasmUrl })
  const from = new Date(`${MONDAY}T00:00:00+01:00`).getTime()
  const to = from + 7 * 86_400_000
  const events: Events = {}
  const add = (ev: Omit<Ev, "id" | "hue" | "title">, n: number) => {
    const id = `e${Object.keys(events).length}`
    events[id] = { ...ev, id, hue: HUES[n % 4], title: TITLES[n % TITLES.length] }
  }
  for (let i = 0; i < series; i++) {
    const min = 420 + ((i * 105) % 780)
    const start = `2026-11-02T${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`
    const found: { start: number; end: number }[] = JSON.parse(
      expand_json("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", start, "Europe/Berlin", 45, from, to),
    )
    for (const { start: s, end } of found) {
      const day = Math.floor((s - from) / 86_400_000)
      const base = from + day * 86_400_000
      add({ day, startMin: (s - base) / 60_000, endMin: (end - base) / 60_000 }, i)
    }
  }
  for (let i = 0; i < single; i++) {
    const startMin = 420 + ((i * 195) % 840)
    add({ day: i % 7, startMin, endMin: startMin + 45 + (i % 4) * 30 }, i + 3)
  }
  const special: Omit<Ev, "id">[] = [
    { day: -2, days: 4, startMin: 0, endMin: 0, hue: "work", title: "Messe Hannover" },
    { day: 3, days: 3, startMin: 0, endMin: 0, hue: "fam", title: "Weihnachten" },
    { day: 4, days: 10, startMin: 0, endMin: 0, hue: "priv", title: "Urlaub" },
    { day: 2, days: 1, startMin: 0, endMin: 0, hue: "fam", title: "Geburtstag Oma" },
    { day: 0, startMin: 1080, endMin: 1080 + 2 * 1440, hue: "ms", title: "Rufbereitschaft" },
    { day: 1, startMin: 1320, endMin: 1560, hue: "work", title: "Wartungsfenster" },
    { day: 5, startMin: 1260, endMin: 1590, hue: "priv", title: "Konzert" },
  ]
  for (const ev of special) {
    const id = `s${Object.keys(events).length}`
    events[id] = { ...ev, id }
  }
  return events
}
