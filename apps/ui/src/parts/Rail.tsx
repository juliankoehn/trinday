import type { ReactNode } from "react"
import { w } from "../booking/words"
import { t } from "../i18n"
import { Icon, type IconName } from "./icons"

export type Area = "calendar" | "bookings" | "settings"
type Props = { area: Area; tasks: boolean; /** Bookings that wait. */ requests: number; onArea: (area: Area) => void; onTasks: () => void; onSearch: () => void; /** The account at the bottom. */ children?: ReactNode }

/** The way to every part of the app. What belongs to one part sits in the sidebar next to it. */
export function Rail({ area, tasks, requests, onArea, onTasks, onSearch, children }: Props) {
  const button = (icon: IconName, label: string, keys: string, onClick: () => void, current?: boolean, pressed?: boolean, mark?: string) => (
    <button
      type="button" aria-label={[label, mark].filter(Boolean).join(", ")} title={`${label} (${keys})`} aria-current={current ? "page" : undefined} aria-pressed={pressed} onClick={onClick}
      className="relative grid size-10 place-items-center rounded-[10px] text-mute hover:bg-hover hover:text-ink aria-[current=page]:bg-hover aria-[current=page]:text-ink aria-pressed:text-ink [&_svg]:size-5"
    >
      <Icon name={icon} />
      {mark && <span className="absolute top-1.5 right-1.5 size-2 rounded-full border-2 border-side bg-accent box-content" />}
    </button>
  )
  return (
    <nav aria-label={t.areas} className="flex w-14 shrink-0 flex-col items-center gap-1.5 border-r border-line bg-side py-3">
      {button("calendar", t.title, "G", () => onArea("calendar"), area === "calendar")}
      {button("tasks", t.tasks, "U", onTasks, undefined, tasks)}
      {button("link", w.area, "B", () => onArea("bookings"), area === "bookings", undefined, requests ? w.waitingCount(requests) : undefined)}
      {button("search", t.palette, `${t.controlKey} K`, onSearch)}
      <span className="flex-1" />
      {button("settings", t.settings, `${t.controlKey} ,`, () => onArea("settings"), area === "settings")}
      {children}
    </nav>
  )
}
