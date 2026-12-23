import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog"
import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import type { ReactNode } from "react"
import { t } from "../i18n"
import { describeMinutes, TIMED } from "../reminders"
import type { Settings } from "../settings"
import { Choice } from "./Choice"
import { Icon } from "./icons"
import { Toggle } from "./Toggle"

type Props = { open: boolean; settings: Settings; hasShell: boolean; onChange: (part: Partial<Settings>) => void; onClose: () => void }

const Row = ({ title, text, children }: { title: string; text?: string; children: ReactNode }) => (
  <div className="flex min-h-13 items-center gap-6 border-t border-line py-2 first:border-t-0">
    <div className="flex-1">
      <div className="font-medium">{title}</div>
      {text && <div className="text-mute">{text}</div>}
    </div>
    {children}
  </div>
)

export function Preferences({ open, settings, hasShell, onChange, onClose }: Props) {
  const toggle = (name: "preview" | "notify" | "background", title: string, text: string) => (
    <Row title={title} text={text}>
      <Toggle label={title} checked={settings[name]} onChange={(on) => onChange({ [name]: on })} />
    </Row>
  )
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className="popup fixed inset-0 z-40 m-auto h-fit max-h-[85vh] w-130 overflow-y-auto p-5">
        <div className="mb-2 flex items-center">
          <DialogTitle className="flex-1 text-[15px] font-semibold">{t.settings}</DialogTitle>
          <DialogClose aria-label={t.close} className="icon-button -mr-1.5"><Icon name="close" /></DialogClose>
        </div>
        <Row title={t.appearance}>
          <SegmentedControl aria-label={t.appearance} value={settings.theme} onValueChange={(theme) => theme && onChange({ theme: theme as Settings["theme"] })} className="flex gap-0.5 rounded-[9px] bg-hover p-0.5">
            {(["light", "dark", "system"] as const).map((name) => (
              <SegmentedControlItem key={name} value={name} className="h-6.5 cursor-pointer rounded-[7px] px-3 font-medium text-mute data-checked:bg-raised data-checked:text-ink data-checked:shadow-sm">{t.themes[name]}</SegmentedControlItem>
            ))}
          </SegmentedControl>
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
        {hasShell && toggle("notify", t.notifications, t.notificationsText)}
        {hasShell && toggle("background", t.background, t.backgroundText)}
        {toggle("preview", t.previewSetting, t.previewText)}
      </DialogContent>
    </Dialog>
  )
}
