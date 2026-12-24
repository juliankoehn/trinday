import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import type { ReactNode } from "react"
import { languages, t } from "../i18n"
import { ALL_DAY, describeMinutes, TIMED } from "../reminders"
import type { Section } from "../route"
import { type Call, CALLS } from "../calls"
import type { Settings } from "../settings"
import { Sign, signOfService } from "./brands"
import { Choice } from "./Choice"
import { Icon, type IconName } from "./icons"
import { cityOf, offsetOf } from "../zones"
import { PlaceSettings } from "./PlaceSettings"
import { Toggle } from "./Toggle"
import { type UpdateState, VersionRow } from "./Updates"
import { ZonePicker } from "./ZonePicker"

type Props = { settings: Settings; /** Those a connected account can make. */ calls: Call[]; hasShell: boolean; updates?: UpdateState; /** The section about the account, when there is one. */ account?: ReactNode; /** The section about integrations, with its own headings. */ integrations: ReactNode; /** The section about busy copies. */ mirrors: ReactNode; section: Section; onSection: (section: Section) => void; onChange: (part: Partial<Settings>) => void }

export const Row = ({ title, text, children }: { title: string; text?: string; children: ReactNode }) => (
  <div className="flex min-h-14 items-center gap-6 border-t border-line py-2.5 first:border-t-0 phone:flex-wrap phone:gap-y-2">
    <div className="flex-1 phone:basis-48">
      <div className="font-medium">{title}</div>
      {text && <div className="text-mute">{text}</div>}
    </div>
    {children}
  </div>
)

/** In the language itself, so everyone finds theirs. */
const nameOf = (tag: string) => {
  const name = new Intl.DisplayNames([tag], { type: "language" }).of(tag) ?? tag
  return name.charAt(0).toLocaleUpperCase(tag) + name.slice(1)
}
const ICONS: Record<Section, IconName> = { general: "settings", place: "pin", events: "calendar", integrations: "apps", mirrors: "copy", keys: "keyboard", account: "user" }

export function Preferences({ settings, calls, hasShell, updates, account, integrations, mirrors, section, onSection, onChange }: Props) {
  const usual = settings.usualPlace
  const toggle = (name: "preview" | "notify" | "background" | "weekends", title: string, text: string) => (
    <Row title={title} text={text}>
      <Toggle label={title} checked={settings[name]} onChange={(on) => onChange({ [name]: on })} />
    </Row>
  )
  return (
    <>
      <nav aria-label={t.settings} className="flex w-59 shrink-0 flex-col gap-0.5 border-r border-line bg-side px-3.5 py-3 phone:w-auto phone:flex-row phone:gap-1 phone:overflow-x-auto phone:border-r-0 phone:border-b phone:px-2 phone:py-2 phone:[scrollbar-width:none]">
        <h1 className="mb-2 px-1.5 text-xl font-semibold tracking-tight phone:sr-only">{t.settings}</h1>
        {(Object.keys(ICONS) as Section[]).filter((name) => name !== "account" || account).map((name) => (
          <button key={name} type="button" aria-current={section === name ? "page" : undefined} onClick={() => onSection(name)} className={`${name === "keys" ? "phone:hidden" : ""} flex h-8.5 items-center gap-2.5 rounded-[7px] px-2 phone:h-10 phone:shrink-0 phone:px-3 text-left hover:bg-hover aria-[current=page]:bg-hover aria-[current=page]:font-semibold`}>
            <Icon name={ICONS[name]} />{t.sections[name]}
          </button>
        ))}
      </nav>
      <main className="min-w-0 flex-1 overflow-y-auto px-10 py-4 phone:min-h-0 phone:px-4">
        <div className="max-w-160">
          {section !== "integrations" && <h2 className="mb-2 text-xl font-semibold tracking-tight">{t.sections[section]}</h2>}
          {section === "general" && (
            <>
              <Row title={t.appearance}>
                <SegmentedControl aria-label={t.appearance} value={settings.theme} onValueChange={(theme) => theme && onChange({ theme: theme as Settings["theme"] })} className="flex gap-0.5 rounded-[9px] bg-hover p-0.5">
                  {(["light", "dark", "system"] as const).map((name) => (
                    <SegmentedControlItem key={name} value={name} className="h-6.5 phone:h-9 cursor-pointer rounded-[7px] px-3 font-medium text-mute data-checked:bg-raised data-checked:text-ink data-checked:shadow-sm">{t.themes[name]}</SegmentedControlItem>
                  ))}
                </SegmentedControl>
              </Row>
              <Row title={t.language} text={t.languageText}>
                <span className="w-48"><Choice label={t.language} value={settings.language ?? "auto"} items={[{ value: "auto", label: t.languageAuto }, ...languages.map((tag) => ({ value: tag, label: nameOf(tag) }))]} onChange={(tag) => onChange({ language: tag === "auto" ? null : tag })} /></span>
              </Row>
              {toggle("weekends", t.weekends, t.weekendsText)}
              <Row title={t.zones} text={t.zonesText}>
                <div className="flex w-56 flex-col gap-1.5">
                  {settings.zones.map((zone) => (
                    <span key={zone} className="flex h-7.5 phone:h-10 items-center rounded-[7px] bg-side pl-2">
                      <span className="flex-1 truncate">{cityOf(zone)} <span className="text-mute">{offsetOf(zone)}</span></span>
                      <button type="button" aria-label={t.removeZone(cityOf(zone))} onClick={() => onChange({ zones: settings.zones.filter((other) => other !== zone) })} className="icon-button"><Icon name="close" /></button>
                    </span>
                  ))}
                  {settings.zones.length < 3 && <ZonePicker label={t.addZone} placeholder={t.addZone} value={null} without={settings.zones} onChange={(zone) => onChange({ zones: [...settings.zones, zone] })} />}
                </div>
              </Row>
              {hasShell && toggle("notify", t.notifications, t.notificationsText)}
              {hasShell && toggle("background", t.background, t.backgroundText)}
              {updates && <VersionRow updates={updates} />}
            </>
          )}
          {section === "place" && <PlaceSettings settings={settings} onChange={onChange} />}
          {section === "events" && (
            <>
              <Row title={t.usualPlace} text={calls.length ? t.usualPlaceText : t.usualPlaceConnect}>
                <span className="flex w-48 flex-col gap-1.5">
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
                <span className="w-48">
                  <Choice
                    label={t.defaultReminder}
                    value={String(settings.remind ?? "none")}
                    items={[{ value: "none", label: t.noReminder }, ...TIMED.map((minutes) => ({ value: String(minutes), label: describeMinutes(minutes, false) }))]}
                    onChange={(next) => onChange({ remind: next === "none" ? null : Number(next) })}
                  />
                </span>
              </Row>
              <Row title={t.allDayReminder} text={t.allDayReminderText}>
                <span className="w-48">
                  <Choice
                    label={t.allDayReminder}
                    value={String(settings.remindAllDay ?? "none")}
                    items={[{ value: "none", label: t.noReminder }, ...ALL_DAY.map((minutes) => ({ value: String(minutes), label: describeMinutes(minutes, true) }))]}
                    onChange={(next) => onChange({ remindAllDay: next === "none" ? null : Number(next) })}
                  />
                </span>
              </Row>
              {toggle("preview", t.previewSetting, t.previewText)}
            </>
          )}
          {section === "integrations" && integrations}
          {section === "mirrors" && mirrors}
          {section === "account" && account}
          {section === "keys" && (
            <dl>
              {t.keys.map(([keys, text]) => (
                <div key={keys} className="flex min-h-10 items-center border-t border-line first:border-t-0">
                  <dt className="w-44"><kbd className="rounded-[5px] bg-side px-2 py-1 font-sans font-medium">{keys}</kbd></dt>
                  <dd>{text}</dd>
                </div>
              ))}
            </dl>
          )}
        </div>
      </main>
    </>
  )
}
