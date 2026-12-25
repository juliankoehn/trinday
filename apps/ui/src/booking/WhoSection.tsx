import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible"
import { t } from "../i18n"
import { Choice } from "../parts/Choice"
import { Icon } from "../parts/icons"
import { Row } from "../parts/Preferences"
import { Tick } from "../parts/Tick"
import { Toggle } from "../parts/Toggle"
import { callsOf } from "./draft"
import { Amount } from "./Offers"
import { MOST, Narrow, numbers, type SectionProps } from "./OfferSections"
import { type Colleague, forEveryone, type Priority, turnOf, type Who, withTurn } from "./team"
import { w } from "./words"

const PARTS = ["turns", "always"] as const
const PRIORITIES: Priority[] = ["high", "normal", "low"]
const COUNTED: Who["counted"][] = ["offer", "team"]
const PERIODS: Who["period"][] = ["recent", "month", "all"]
const MOVING: Who["moving"][] = ["keep", "always", "anew"]

/** Who of the team takes the bookings, and how they are shared out. */
export function WhoSection({ draft, set, setup, onGo }: SectionProps) {
  const who = draft.who!
  const { people } = setup.team!
  const change = (next: Partial<Who>) => set({ who: { ...who, ...next } })
  const common = setup.schedules.some(({ id }) => id === who.scheduleId)
  const taking = people.filter(({ id }) => turnOf(who, id))
  const always = taking.filter(({ id }) => turnOf(who, id)!.always)
  const turning = taking.filter((one) => !always.includes(one))
  const calls = callsOf(draft)
  /** Only whoever leads makes the link, and that is the first who can. */
  const linked = always.some((one) => !one.problems.length && calls.every((call) => one.calls.includes(call)))
  const problemsOf = (one: Colleague) => [
    ...one.problems.filter((problem) => problem !== "hours" || !common).map((problem) => w.team.problems[problem]),
    // Without a calendar at all there is nothing to say about its service.
    ...(linked || (always.length > 0 && !always.includes(one)) || one.problems.includes("calendar") ? [] : calls.filter((call) => !one.calls.includes(call)).map((call) => w.team.noCall(t.services[call]))),
  ]
  const most = (name: "perDay" | "perWeek", label: string) => (
    <Row title={label}><Narrow><Choice label={label} value={String(draft[name] ?? "none")} items={[{ value: "none", label: w.noLimit }, ...numbers(MOST, draft[name] ?? 1, String)]} onChange={(next) => set({ [name]: next === "none" ? null : Number(next) })} /></Narrow></Row>
  )
  return (
    <>
      <p className="mb-3 leading-relaxed text-mute">{!always.length ? w.team.whoText : turning.length ? w.team.whoMixed : w.team.whoAlways}</p>
      <Row title={w.team.everyone} text={w.team.everyoneText}><Toggle label={w.team.everyone} checked={who.everyone} onChange={(on) => set({ who: forEveryone(who, people, on) })} /></Row>
      <ul className="border-t border-line py-2">
        {people.map((one) => {
          const takes = turnOf(who, one.id) !== undefined
          const problems = takes ? problemsOf(one) : []
          const name = <span className="min-w-0 flex-1 truncate">{one.name}</span>
          return (
            <li key={one.id} className="py-0.5">
              <div className="flex items-center gap-3">
                <div className="min-w-0 flex-1">{who.everyone ? <div className="flex min-h-8 items-center">{name}</div> : <Tick label={one.name} checked={takes} onChange={() => set({ who: withTurn(who, one.id, takes ? undefined : {}) })}>{name}</Tick>}</div>
                {takes && <span className="w-36 shrink-0"><Choice label={w.team.partOf(one.name)} value={always.includes(one) ? "always" : "turns"} items={PARTS.map((value) => ({ value, label: w.team.parts[value] }))} onChange={(next) => set({ who: withTurn(who, one.id, { always: next === "always" }) })} /></span>}
              </div>
              {problems.length > 0 && <p className={`pb-1 text-danger ${who.everyone ? "" : "pl-7"}`}>{problems.join(" ")}</p>}
            </li>
          )
        })}
      </ul>
      <Row title={w.schedule} text={common ? w.team.commonHoursText : w.team.ownHoursText}>
        <Narrow><Choice label={w.schedule} value={common ? who.scheduleId! : "own"} items={[{ value: "own", label: w.team.ownHours }, ...setup.schedules.map(({ id, name }) => ({ value: id, label: name }))]} onChange={(next) => change({ scheduleId: next === "own" ? null : next })} /></Narrow>
      </Row>
      {common && <button type="button" onClick={() => onGo({ tab: "hours", item: who.scheduleId! })} className="button mb-3 bg-side">{w.editSchedule}</button>}
      <Collapsible className="border-t border-line">
        <CollapsibleTrigger className="group flex min-h-14 w-full items-center gap-3 rounded-[7px] py-2.5 text-left">
          <span className="min-w-0 flex-1"><span className="block font-medium">{w.team.rules}</span><span className="block text-mute">{turning.length ? w.team.rulesText : w.team.limitsText}</span></span>
          <span className="transition-transform group-data-open:rotate-180 motion-reduce:transition-none"><Icon name="down" /></span>
        </CollapsibleTrigger>
        <CollapsiblePanel>
          {turning.map((one) => {
            const turn = turnOf(who, one.id)!
            return (
              <div key={one.id} role="group" aria-label={one.name} className="flex flex-wrap items-center gap-x-3 gap-y-2 border-t border-line py-2.5">
                <span className="min-w-30 flex-1 truncate">{one.name}</span>
                <span className="w-44 phone:flex-1"><Choice label={w.team.priority(one.name)} value={turn.priority} items={PRIORITIES.map((value) => ({ value, label: w.team.priorities[value] }))} onChange={(priority) => set({ who: withTurn(who, one.id, { priority: priority as Priority }) })} /></span>
                <span className="flex items-center gap-1.5"><Amount label={w.team.share(one.name)} min={10} max={500} step={10} value={turn.share} onChange={(share) => set({ who: withTurn(who, one.id, { share }) })} />%</span>
              </div>
            )
          })}
          {turning.length > 0 && <>
          <p className="border-t border-line py-2.5 leading-relaxed text-mute">{w.team.orderText}</p>
          <Row title={w.team.counted}><Narrow><Choice label={w.team.counted} value={who.counted} items={COUNTED.map((value) => ({ value, label: w.team.countedOf[value] }))} onChange={(next) => change({ counted: next as Who["counted"] })} /></Narrow></Row>
          <Row title={w.team.period}><Narrow><Choice label={w.team.period} value={who.period} items={PERIODS.map((value) => ({ value, label: w.team.periods[value] }))} onChange={(next) => change({ period: next as Who["period"] })} /></Narrow></Row>
          <Row title={w.team.moving}><Narrow><Choice label={w.team.moving} value={who.moving} items={MOVING.map((value) => ({ value, label: w.team.movings[value] }))} onChange={(next) => change({ moving: next as Who["moving"] })} /></Narrow></Row>
          </>}
          {most("perDay", w.team.perDay)}
          {most("perWeek", w.team.perWeek)}
        </CollapsiblePanel>
      </Collapsible>
    </>
  )
}
