import { useEffect, useRef, useState } from "react"
import { ApiError, type BrandCommand, type OwnBrand } from "../api"
import { type Brand, Card } from "../book/Card"
import { Icon } from "../parts/icons"
import { Row } from "../parts/Preferences"
import { Toggle } from "../parts/Toggle"
import type { Store } from "../store"
import { type Picture, shrink } from "./picture"
import { w } from "./words"

/** Dark enough for white text. */
const COLORS = ["#1c4480", "#2563c9", "#0f6b70", "#17573a", "#7d4208", "#b3420e", "#a32035", "#57328a"]
const WAIT = 500

type Props = { store: Store; team?: string; name: string; onPlan: () => void; onMessage: (text: string) => void }

/** How the booking page looks to guests. Every change counts at once. */
export function Look({ store, team, name, onPlan, onMessage }: Props) {
  const [brand, setBrand] = useState<OwnBrand>()
  const [failed, setFailed] = useState(false)
  const [round, setRound] = useState(0)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState<Picture>()
  /** The colour picker tells of every step, so only the last one is sent. */
  const waiting = useRef<{ timer: number; send: () => void }>(undefined)
  useEffect(() => {
    let live = true
    store.brand(team).then((found) => live && (setBrand(found), setFailed(false)), () => live && setFailed(true))
    return () => void (live = false)
  }, [store, team, round])
  useEffect(() => () => {
    clearTimeout(waiting.current?.timer)
    waiting.current?.send()
  }, [])

  async function send(command: BrandCommand) {
    setError(undefined)
    try {
      const next = await store.brand(team, command)
      // Something newer may be chosen by now.
      setBrand((now) => (waiting.current && now ? { ...next, color: now.color, plain: now.plain } : next))
      return true
    } catch (error) {
      setError(error instanceof ApiError && error.kind === "plan" ? w.look.plan : error instanceof ApiError && error.kind === "invalid" ? w.look.tooLarge : w.failed)
      setRound((round) => round + 1)
    }
  }
  function style(change: Partial<Pick<Brand, "color" | "plain">>) {
    const next = { ...brand!, ...change }
    setBrand(next)
    clearTimeout(waiting.current?.timer)
    const now = () => {
      waiting.current = undefined
      void send({ action: "style", color: next.color, plain: next.plain })
    }
    waiting.current = { timer: window.setTimeout(now, WAIT), send: now }
  }
  async function put(picture: Picture, file?: File) {
    setBusy(picture)
    try {
      const image = file && (await shrink(file, picture).catch(() => undefined))
      if (file && !image) return setError(w.look.unreadable)
      if (await send({ action: "picture", picture, image: image ?? null })) onMessage(w.saved)
    } finally {
      setBusy(undefined)
    }
  }
  if (failed) return <p role="status" className="text-mute">{w.failed} <button type="button" onClick={() => setRound(round + 1)} className="button ml-1.5 inline-flex bg-side">{w.retry}</button></p>
  if (!brand) return <p className="text-mute">{w.loading}</p>
  const { included } = brand
  const own = brand.color && !COLORS.includes(brand.color)
  return (
    <div className="gap-x-14 @5xl:grid @5xl:grid-cols-[minmax(0,26rem)_minmax(0,1fr)]">
      <div>
        {!included && (
          <div role="status" className="mb-4 rounded-xl border border-line bg-side p-4">
            <p className="font-medium">{w.look.proTitle}</p>
            <p className="mt-0.5 leading-relaxed text-mute">{brand.color || brand.plain || brand.logo || brand.cover ? w.look.kept : w.look.proText}</p>
            <button type="button" onClick={onPlan} className="button primary mt-3">{w.look.toPlan}</button>
          </div>
        )}
        <fieldset className="mb-5">
          <legend className="font-semibold">{w.look.color}</legend>
          <p className="mb-2 text-mute">{w.look.colorText}</p>
          <div className="flex flex-wrap items-center gap-2">
            {[null, ...COLORS].map((color) => (
              <button
                key={color} type="button" disabled={!included && color !== null} aria-label={color ? `${w.look.color} ${color}` : w.look.usual} aria-pressed={brand.color === color} title={color ?? w.look.usual} onClick={() => style({ color })}
                className="size-8 rounded-full border-2 border-paper outline-offset-0 aria-pressed:outline-2 aria-pressed:outline-ink disabled:opacity-45 phone:size-10" style={{ background: color ?? "var(--color-ink)" }}
              />
            ))}
            <label className={`button relative bg-side focus-within:outline-2 ${included ? "cursor-pointer" : "opacity-45"} ${own ? "outline-2 outline-ink" : ""}`}>
              {own && <span className="size-3.5 rounded-full" style={{ background: brand.color! }} />}{w.look.ownColor}
              <input type="color" disabled={!included} aria-label={w.look.ownColor} value={brand.color ?? "#1b1f24"} onChange={(event) => style({ color: event.target.value.toLowerCase() })} className="absolute inset-0 size-full cursor-pointer opacity-0 disabled:cursor-default" />
            </label>
          </div>
        </fieldset>
        {(["logo", "cover"] as const).map((picture) => (
          <Row key={picture} title={w.look[picture]} text={w.look[`${picture}Text`]}>
            <div className="flex items-center gap-1.5">
              {brand[picture] && <button type="button" disabled={busy === picture} onClick={() => void put(picture)} aria-label={w.look.removes[picture]} className="button">{w.look.remove}</button>}
              <label className={`button relative bg-side focus-within:outline-2 ${included && busy !== picture ? "cursor-pointer" : "opacity-45"}`}>
                {busy === picture ? w.look.loads : brand[picture] ? w.look.replace : w.look.choose}
                <input
                  type="file" accept="image/*" aria-label={w.look[picture]} disabled={!included || busy === picture} className="absolute inset-0 size-full cursor-pointer opacity-0 file:cursor-pointer disabled:cursor-default"
                  onChange={(event) => {
                    const file = event.target.files?.[0]
                    // The same file can be chosen again.
                    event.target.value = ""
                    if (file) void put(picture, file)
                  }}
                />
              </label>
            </div>
          </Row>
        ))}
        <Row title={w.look.plain} text={w.look.plainText}><Toggle label={w.look.plain} checked={brand.plain} disabled={!included && !brand.plain} onChange={(plain) => style({ plain })} /></Row>
        {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      </div>
      <section aria-label={w.preview} className="mt-6 @5xl:mt-0">
        <h3 className="mb-2 font-semibold">{w.preview}</h3>
        {/* Always light, like the page itself. */}
        <div inert data-theme="light" className="rounded-2xl border border-line bg-side px-5 py-7 text-[14px] text-ink">
          <Card brand={brand}>
            <p className="text-xl font-semibold tracking-tight wrap-anywhere">{w.bookWith(name)}</p>
            <p className="mt-1.5 mb-5 text-mute">{w.look.sampleText}</p>
            <div className="mb-5 flex gap-2">
              {[12, 13, 14, 15, 16].map((day) => <span key={day} className={`grid size-9 place-items-center rounded-full font-semibold ${day === 14 ? "branded bg-brand text-on-brand" : "bg-hover"}`} data-day={day === 14 ? "" : undefined}>{day}</span>)}
            </div>
            <span className="button primary h-10 w-fit px-5"><Icon name="check" />{w.book}</span>
          </Card>
        </div>
      </section>
    </div>
  )
}
