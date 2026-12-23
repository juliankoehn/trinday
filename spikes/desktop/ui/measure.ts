export type Frames = { baselineMs: number; p95Ms: number; maxMs: number; frames: number }

const frame = () => new Promise<number>((resolve) => requestAnimationFrame(resolve))
const at = (sorted: number[], q: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * q))]
const round = (n: number) => Math.round(n * 10) / 10

async function record(ms: number, step?: (t: number) => void): Promise<number[]> {
  const start = await frame()
  const deltas: number[] = []
  let last = start
  while (last - start < ms) {
    step?.((last - start) / ms)
    const now = await frame()
    deltas.push(now - last)
    last = now
  }
  return deltas.sort((a, b) => a - b)
}

/** Runs `step` once a frame with progress 0..1 and compares frame times with an idle page. */
export async function measure(step: (t: number) => void, idleMs = 2000, runMs = 5000): Promise<Frames> {
  const idle = await record(idleMs)
  const busy = await record(runMs, step)
  return { baselineMs: round(at(idle, 0.5)), p95Ms: round(at(busy, 0.95)), maxMs: round(busy[busy.length - 1]), frames: busy.length }
}

export async function measureDrag(el: HTMLElement, area: DOMRect): Promise<Frames & { moved: boolean }> {
  const box = el.getBoundingClientRect()
  const from = { x: box.left + box.width / 2, y: box.top + 8 }
  const send = (type: string, x: number, y: number, on: EventTarget) =>
    on.dispatchEvent(
      new PointerEvent(type, { clientX: x, clientY: y, pointerId: 1, isPrimary: true, button: 0, buttons: 1, bubbles: true, cancelable: true, pointerType: "mouse" }),
    )
  let last = from
  let moved = false
  let down = false
  const result = await measure((t) => {
    if (!down) {
      down = true
      send("pointerdown", from.x, from.y, el)
    }
    last = {
      x: area.left + area.width * (0.5 + 0.45 * Math.sin(t * Math.PI * 6)),
      y: area.top + area.height * (0.5 + 0.4 * Math.sin(t * Math.PI * 14)),
    }
    send("pointermove", last.x, last.y, document)
    moved ||= el.hasAttribute("data-dragging")
  })
  send("pointercancel", last.x, last.y, document)
  return { ...result, moved }
}

export function measureScroll(el: HTMLElement): Promise<Frames> {
  const range = el.scrollHeight - el.clientHeight
  return measure((t) => {
    el.scrollTop = range * (0.5 - 0.5 * Math.cos(t * Math.PI * 6))
  })
}
