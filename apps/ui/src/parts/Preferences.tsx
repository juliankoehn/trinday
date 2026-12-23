import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import type { ReactNode } from "react"
import { t } from "../i18n"
import { describeMinutes, TIMED } from "../reminders"
import type { Settings } from "../settings"
import { Choice } from "./Choice"
import { Icon, type IconName } from "./icons"
import { Toggle } from "./Toggle"

export type Section = "general" | "events" | "keys"
type Props = { settings: Settings; hasShell: boolean; section: Section; onSection: (section: Section) => void; onChange: (part: Partial<Settings>) => void }

const Row = ({ title, text, children }: { title: string; text?: string; children: ReactNode }) => (
  <div className="flex min-h-14 items-center gap-6 border-t border-line py-2.5 first:border-t-0">
    <div className="flex-1">
      <div className="font-medium">{title}</div>
      {text && <div className="text-mute">{text}</div>}
    </div>
    {children}
  </div>
)

const ICONS: Record<Section, IconName> = { general: "settings", events: "calendar", keys: "keyboard" }

export function Preferences({ settings, hasShell, section, onSection, onChange }: Props) {
  const toggle = (name: "preview" | "notify" | "background" | "weekends", title: string, text: string) => (
    <Row title={title} text={text}>
      <Toggle label={title} checked={settings[name]} onChange={(on) => onChange({ [name]: on })} />
    </Row>
  )
  return (
    <>
      <nav aria-label={t.settings} className="flex w-59 shrink-0 flex-col gap-0.5 border-r border-line bg-side px-3.5 py-3">
        <h1 className="mb-2 px-1.5 text-xl font-semibold tracking-tight">{t.settings}</h1>
        {(Object.keys(ICONS) as Section[]).map((name) => (
          <button key={name} type="button" aria-current={section === name ? "page" : undefined} onClick={() => onSection(name)} className="flex h-8.5 items-center gap-2.5 rounded-[7px] px-2 text-left hover:bg-hover aria-[current=page]:bg-hover aria-[current=page]:font-semibold">
            <Icon name={ICONS[name]} />{t.sections[name]}
          </button>
        ))}
      </nav>
      <main className="min-w-0 flex-1 overflow-y-auto px-10 py-4">
        <div className="max-w-160">
          <h2 className="mb-2 text-xl font-semibold tracking-tight">{t.sections[section]}</h2>
          {section === "general" && (
            <>
              <Row title={t.appearance}>
                <SegmentedControl aria-label={t.appearance} value={settings.theme} onValueChange={(theme) => theme && onChange({ theme: theme as Settings["theme"] })} className="flex gap-0.5 rounded-[9px] bg-hover p-0.5">
                  {(["light", "dark", "system"] as const).map((name) => (
                    <SegmentedControlItem key={name} value={name} className="h-6.5 cursor-pointer rounded-[7px] px-3 font-medium text-mute data-checked:bg-raised data-checked:text-ink data-checked:shadow-sm">{t.themes[name]}</SegmentedControlItem>
                  ))}
                </SegmentedControl>
              </Row>
              {toggle("weekends", t.weekends, t.weekendsText)}
              {hasShell && toggle("notify", t.notifications, t.notificationsText)}
              {hasShell && toggle("background", t.background, t.backgroundText)}
            </>
          )}
          {section === "events" && (
            <>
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
              {toggle("preview", t.previewSetting, t.previewText)}
            </>
          )}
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
