import type { ReactNode } from "react"
import type { Calendar } from "../api"
import { type Call, CALLS } from "../calls"
import { nameOf } from "../catalog"
import { t } from "../i18n"
import { ALL_DAY, describeMinutes, TIMED } from "../reminders"
import type { Settings } from "../settings"
import type { State, Store } from "../store"
import { Brand, type BrandName, Sign, signOfProvider, signOfService } from "./brands"
import { CalendarSwitches, HomeBadge } from "./CalendarSwitches"
import { Choice, Swatch } from "./Choice"
import { Icon } from "./icons"
import { Row } from "./Preferences"

const Panel = ({ title, text, action, children }: { title: string; text: string; action?: ReactNode; children: ReactNode }) => (
  <section aria-label={title} className="mt-4 overflow-hidden rounded-xl border border-line">
    <header className="flex items-center gap-4 border-b border-line bg-side px-5 py-3.5 phone:px-4">
      <div className="min-w-0 flex-1">
        <h3 className="font-semibold">{title}</h3>
        <p className="leading-relaxed text-mute">{text}</p>
      </div>
      {action}
    </header>
    {children}
  </section>
)

type Props = {
  settings: Settings; state: State; store: Store
  /** Those a connected account can make. */
  calls: Call[]
  /** Those new events can go to, and the one they go to now. */
  writable: Calendar[]; home?: Calendar
  onChange: (part: Partial<Settings>) => void
  /** Opens the page of an integration, or all of them. */
  onOpen: (integration?: string) => void
  onMessage: (text: string) => void
}

export function CalendarSettings({ settings, state, store, calls, writable, home, onChange, onOpen, onMessage }: Props) {
  const usual = settings.usualPlace
  const online = state.status === "ready"
  const own = [...state.calendars.values()].filter((calendar) => !calendar.connection)
  const labelOf = (calendar: Calendar) => {
    const connection = state.connections.find((one) => one.id === calendar.connection)
    return connection ? `${calendar.name} (${nameOf(connection.provider)})` : calendar.name
  }
  return (
    <>
      <Panel title={t.newEvents} text={t.newEventsText}>
        <div className="px-5 py-1 phone:px-4">
          {home && (
            <Row title={t.homeCalendar} text={t.homeCalendarText}>
              <span className="w-60">
                <Choice label={t.homeCalendar} value={home.id} items={writable.map((one) => ({ value: one.id, label: labelOf(one), mark: <Swatch color={one.color} /> }))} onChange={(homeCalendar) => onChange({ homeCalendar })} />
              </span>
            </Row>
          )}
          <Row title={t.usualPlace} text={calls.length ? t.usualPlaceText : t.usualPlaceConnect}>
            <span className="flex w-60 flex-col gap-1.5">
              <Choice
                label={t.usualPlace}
                value={usual.kind}
                items={[
                  { value: "none", label: t.noPlace },
                  ...CALLS.filter((call) => calls.includes(call) || usual.kind === call).map((call) => ({ value: call, label: t.services[call], mark: <Sign name={signOfService(call)} /> })),
                  { value: "text", label: t.ownPlace, mark: <Icon name="pin" /> },
                ]}
                onChange={(kind) => onChange({ usualPlace: { ...usual, kind: kind as typeof usual.kind } })}
              />
              {usual.kind === "text" && <input aria-label={t.ownPlace} value={usual.text} maxLength={1000} onChange={(event) => onChange({ usualPlace: { ...usual, text: event.target.value } })} className="field" />}
            </span>
          </Row>
          <Row title={t.defaultReminder} text={t.defaultReminderText}>
            <span className="w-60">
              <Choice
                label={t.defaultReminder}
                value={String(settings.remind ?? "none")}
                items={[{ value: "none", label: t.noReminder }, ...TIMED.map((minutes) => ({ value: String(minutes), label: describeMinutes(minutes, false) }))]}
                onChange={(next) => onChange({ remind: next === "none" ? null : Number(next) })}
              />
            </span>
          </Row>
          <Row title={t.allDayReminder} text={t.allDayReminderText}>
            <span className="w-60">
              <Choice
                label={t.allDayReminder}
                value={String(settings.remindAllDay ?? "none")}
                items={[{ value: "none", label: t.noReminder }, ...ALL_DAY.map((minutes) => ({ value: String(minutes), label: describeMinutes(minutes, true) }))]}
                onChange={(next) => onChange({ remindAllDay: next === "none" ? null : Number(next) })}
              />
            </span>
          </Row>
        </div>
      </Panel>
      <Panel title={t.calendarsHere} text={t.calendarsHereText} action={<button type="button" onClick={() => onOpen()} className="button shrink-0 border border-line bg-paper"><Icon name="plus" />{t.addAccount}</button>}>
        {state.connections.map((connection) => (
          <section key={connection.id} aria-label={`${nameOf(connection.provider)}, ${connection.account}`} className="border-b border-line px-5 py-4 last:border-b-0 phone:px-4">
            <div className="mb-3 flex items-center gap-3">
              {signOfProvider(connection.provider) !== "cloud" && <Brand name={connection.provider as BrandName} />}
              <div className="min-w-0 flex-1">
                <h4 className="font-semibold">{nameOf(connection.provider)}</h4>
                <p className="truncate text-mute">{connection.account}</p>
                {connection.state === "signIn" && <p className="text-danger">{t.signInNeeded}</p>}
              </div>
              <button type="button" aria-label={`${t.manage}: ${nameOf(connection.provider)}, ${connection.account}`} onClick={() => onOpen(connection.provider)} className="button shrink-0 bg-side">{t.manage}</button>
            </div>
            <CalendarSwitches connection={connection} store={store} online={online} home={home?.connection === connection.id ? home.name : undefined} onMessage={onMessage} />
          </section>
        ))}
        {own.length > 0 && (
          <section aria-label={t.ownCalendar} className="px-5 py-4 phone:px-4">
            <h4 className="mb-1.5 font-semibold">{t.ownCalendar}</h4>
            <ul>
              {own.map((one) => <li key={one.id} className="flex min-h-8 items-center gap-2.5"><Swatch color={one.color} /><span className="truncate">{one.name}</span>{one.id === home?.id && <HomeBadge />}</li>)}
            </ul>
          </section>
        )}
      </Panel>
    </>
  )
}
