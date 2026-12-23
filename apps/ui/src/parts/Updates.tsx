import { useCallback, useEffect, useRef, useState } from "react"
import { t } from "../i18n"
import type { Updates, Versions } from "../shell"
import { Row } from "./Preferences"

const HOURS = 3_600_000
type Phase = "idle" | "looking" | "installing"
export type UpdateState = { versions: Versions; phase: Phase; /** What to tell the user about the last attempt. */ message?: string; look(): void; install(): void }

/** Looks for a newer version now and then. Undefined where the app does not update itself. */
export function useUpdates(updates: Updates | undefined): UpdateState | undefined {
  const [versions, setVersions] = useState<Versions>()
  const [phase, setPhase] = useState<Phase>("idle")
  const [message, setMessage] = useState<string>()
  const busy = useRef(false)

  const run = useCallback(async (next: Phase, work: () => Promise<string | undefined>) => {
    if (busy.current) return
    busy.current = true
    setPhase(next)
    setMessage(undefined)
    setMessage(await work())
    setPhase("idle")
    busy.current = false
  }, [])
  /** Without `asked` a failure stays silent, because the next attempt follows anyway. */
  const look = useCallback(
    (asked: boolean) =>
      run("looking", async () => {
        try {
          const found = await updates!.fetch()
          setVersions(found)
          return asked && found && !found.ready ? t.upToDate : undefined
        } catch {
          return asked ? t.updateUnavailable : undefined
        }
      }),
    [updates, run],
  )
  useEffect(() => {
    if (!updates) return
    void look(false)
    const timer = setInterval(() => void look(false), 6 * HOURS)
    return () => clearInterval(timer)
  }, [updates, look])

  if (!updates || !versions) return
  return {
    versions, phase, message,
    look: () => void look(true),
    install: () => void run("installing", () => updates.install().then(() => undefined, (reason) => (reason === "cancelled" ? undefined : t.updateFailed))),
  }
}

export function UpdateNotice({ updates, onInstall }: { updates?: UpdateState; onInstall: () => void }) {
  const [later, setLater] = useState<string>()
  const version = updates?.versions.ready
  if (!updates || !version || later === version) return
  const installing = updates.phase === "installing"
  return (
    <section aria-label={t.updateReady(version)} className="popup fixed bottom-4 left-18 z-20 w-80 p-4">
      <h2 className="font-semibold">{t.updateReady(version)}</h2>
      <p role="status" className={`mt-0.5 ${updates.message === t.updateFailed ? "text-danger" : "text-mute"}`}>{installing ? t.updateInstalling : updates.message ?? t.updateText}</p>
      <div className="mt-3 flex justify-end gap-1.5">
        <button type="button" disabled={installing} onClick={() => setLater(version)} className="button">{t.later}</button>
        <button type="button" disabled={installing} onClick={onInstall} className="button primary">{t.updateInstall}</button>
      </div>
    </section>
  )
}

export const VersionRow = ({ updates: { versions, phase, message, look } }: { updates: UpdateState }) => (
  <Row title={t.version(versions.current)} text={phase === "looking" ? t.updateLooking : versions.ready ? t.updateReady(versions.ready) : message ?? t.versionText}>
    <button type="button" disabled={phase !== "idle"} onClick={look} className="button bg-side">{t.updateLook}</button>
  </Row>
)
