import { type ReactNode, useEffect, useState } from "react"
import type { Included } from "../api"
import { t } from "../i18n"
import type { Store } from "../store"
import { Icon } from "./icons"
import { Panel } from "./Panel"

/** Nothing until the server has said it, and on a server without plans. `asked` is when somebody looks. */
export function useIncluded(store: Store, asked: boolean, /** Looks again with each of these. */ again?: unknown, latest?: Included): Included | undefined {
  const [included, setIncluded] = useState<Included>()
  const [ended, setEnded] = useState(0)
  useEffect(() => {
    if (!asked) return
    let gone = false
    store.included().then((found) => !gone && setIncluded(found), () => undefined)
    return () => {
      gone = true
    }
  }, [store, asked, again, ended])
  useEffect(() => {
    const left = included?.until ? Date.parse(included.until) - Date.now() : 0
    if (left <= 0) return
    // A timer cannot wait longer than this.
    const timer = setTimeout(() => setEnded((n) => n + 1), Math.min(left + 1000, 2 ** 31 - 1))
    return () => clearTimeout(timer)
  }, [included?.until, ended])
  useEffect(() => void (latest && setIncluded(latest)), [latest])
  return included?.plan ? included : undefined
}

export function PlanSettings({ included: { plan, set }, children }: { included: Included; /** What can be done about it. */ children?: ReactNode }) {
  const rows: [string, string | boolean][] = [
    [t.planOffers, set.offers === null ? t.planUnlimited : String(set.offers)],
    [t.planSynced, set.syncedCalendars === null ? t.planUnlimited : String(set.syncedCalendars)],
    [t.planBuffers, set.buffers],
    [t.planTravel, set.travel],
    [t.planQuestions, set.questions],
    [t.planBrand, set.brand],
    [t.planTeams, set.teams],
  ]
  return (
    <>
    <Panel title={t.planNames[plan!]} text={t.planTexts[plan!]}>
      <dl>
        {rows.map(([name, value]) => (
          <div key={name} className="flex min-h-11 items-center gap-4 border-b border-line px-5 last:border-b-0 phone:px-4">
            <dt className="flex-1">{name}</dt>
            <dd className={value === false ? "text-mute" : "font-medium"}>{typeof value === "string" ? value : value ? <><Icon name="check" /><span className="sr-only">{t.planIncluded}</span></> : t.planMissing}</dd>
          </div>
        ))}
      </dl>
    </Panel>
    {children}
    </>
  )
}
