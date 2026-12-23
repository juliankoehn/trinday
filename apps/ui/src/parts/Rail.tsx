import type { ReactNode } from "react"
import { t } from "../i18n"
import { Icon, type IconName } from "./icons"

export type Area = "calendar" | "settings"
type Props = { area: Area; tasks: boolean; onArea: (area: Area) => void; onTasks: () => void; onSearch: () => void; /** The account at the bottom. */ children?: ReactNode }

/** The way to every part of the app. What belongs to one part sits in the sidebar next to it. */
export function Rail({ area, tasks, onArea, onTasks, onSearch, children }: Props) {
  const button = (icon: IconName, label: string, keys: string, onClick: () => void, current?: boolean, pressed?: boolean) => (
    <button
      type="button" aria-label={label} title={`${label} (${keys})`} aria-current={current ? "page" : undefined} aria-pressed={pressed} onClick={onClick}
      className="grid size-10 place-items-center rounded-[10px] text-mute hover:bg-hover hover:text-ink aria-[current=page]:bg-hover aria-[current=page]:text-ink aria-pressed:text-ink [&_svg]:size-5"
    >
      <Icon name={icon} />
    </button>
  )
  return (
    <nav aria-label={t.areas} className="flex w-14 shrink-0 flex-col items-center gap-1.5 border-r border-line bg-side py-3">
      {button("calendar", t.title, "G", () => onArea("calendar"), area === "calendar")}
      {button("tasks", t.tasks, "U", onTasks, undefined, tasks)}
      {button("search", t.palette, `${t.controlKey} K`, onSearch)}
      <span className="flex-1" />
      {button("settings", t.settings, `${t.controlKey} ,`, () => onArea("settings"), area === "settings")}
      {children}
    </nav>
  )
}
