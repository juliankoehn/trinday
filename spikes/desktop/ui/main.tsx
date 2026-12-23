import { useEffect, useState } from "react"
import { createRoot } from "react-dom/client"
import "./app.css"
import { loadEvents } from "./data"
import { measureDrag, measureScroll } from "./measure"
import { WeekGrid } from "./WeekGrid"
import type { Events } from "./week-grid"

declare global {
  interface Window {
    __TAURI__?: { core: { invoke<T>(command: string, args?: object): Promise<T> } }
  }
}
const invoke = window.__TAURI__?.core.invoke
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

const few = await loadEvents(4, 20)
const many = await loadEvents(20, 200)

async function run() {
  const scroller = document.querySelector<HTMLElement>("[data-scroll]")!
  scroller.scrollTop = 400
  await wait(300)
  const area = scroller.getBoundingClientRect()
  const inView = (el: HTMLElement) => {
    const box = el.getBoundingClientRect()
    return box.top > area.top + 100 && box.bottom < area.bottom - 100
  }
  const all = [...document.querySelectorAll<HTMLElement>('[data-slot$="event"]')]
  const drag = await measureDrag(all.find((el) => !("bar" in el.dataset) && inView(el))!, area)
  const bar = await measureDrag(all.find((el) => "bar" in el.dataset)!, area)
  const night = await measureDrag(
    all.find((el) => !("bar" in el.dataset) && inView(el))!,
    new DOMRect(area.left, area.bottom + 200, area.width, 500),
  )
  const scroll = await measureScroll(scroller)
  return { events: document.querySelectorAll('[data-slot$="event"]').length, drag, bar, night, scroll, dpr: devicePixelRatio, size: `${innerWidth}x${innerHeight}`, visible: document.visibilityState }
}

function App() {
  const [dense, setDense] = useState(false)
  const [events, setEvents] = useState<Events>(few)
  const [result, setResult] = useState("")
  const show = (next: boolean) => {
    setDense(next)
    setEvents(next ? many : few)
  }
  const measureNow = async () => {
    setResult("Misst, bitte 30 Sekunden nichts anfassen")
    const text = JSON.stringify(await run().catch((error: unknown) => ({ error: String(error) })))
    setResult(text)
    await invoke?.("report", { result: text })
  }
  useEffect(() => {
    void invoke?.<boolean>("auto_measure").then(async (auto) => {
      if (!auto) return
      show(true)
      await wait(1000)
      await measureNow()
    })
  }, [])
  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-3 px-4 py-2.5">
        <h1 className="text-xl font-semibold tracking-tight">
          Dezember <span className="font-normal text-mute">2026</span>
        </h1>
        <button type="button" className="rounded-[7px] bg-side px-3 py-1.5 font-medium hover:bg-line" onClick={() => show(!dense)}>
          {dense ? "Normale Woche (47 Termine)" : "Volle Woche (307 Termine)"}
        </button>
        <button type="button" className="rounded-[7px] bg-ink px-3 py-1.5 font-medium text-white" onClick={measureNow}>
          Messen
        </button>
        <output className="min-w-0 flex-1 truncate text-xs text-mute">{result}</output>
      </header>
      <WeekGrid events={events} onChange={setEvents} />
    </div>
  )
}

createRoot(document.getElementById("app")!).render(<App />)
