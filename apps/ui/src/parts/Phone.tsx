import { Drawer, DrawerBackdrop, DrawerClose, DrawerContent } from "@ui-sdk/react/drawer"
import { type ReactNode, type TouchEvent, useRef } from "react"
import { w } from "../booking/words"
import type { View } from "../dates"
import { t } from "../i18n"
import { Choice } from "./Choice"
import { Icon, type IconName } from "./icons"
import type { Area } from "./Rail"

type NavProps = { area: Area; tasks: boolean; /** Bookings that wait. */ requests: number; onArea: (area: Area) => void; onTasks: () => void; onSearch: () => void }

/** Takes the place of the rail, within reach of the thumb. */
export function PhoneNav({ area, tasks, requests, onArea, onTasks, onSearch }: NavProps) {
  const button = (icon: IconName, label: string, onClick: () => void, current = false, mark?: string) => (
    <button
      type="button" aria-label={[label, mark].filter(Boolean).join(", ")} aria-current={current ? "page" : undefined} onClick={onClick}
      className="flex h-14 min-w-0 flex-1 flex-col items-center justify-center gap-1 text-[11px] font-medium text-mute aria-[current=page]:text-ink [&_svg]:size-5.5"
    >
      <span className={`relative rounded-full px-4 py-0.5 ${current ? "bg-hover" : ""}`}>
        <Icon name={icon} />
        {mark && <span className="absolute top-0 right-3 box-content size-2 rounded-full border-2 border-side bg-accent" />}
      </span>
      <span className="max-w-full truncate px-0.5">{label}</span>
    </button>
  )
  return (
    <nav aria-label={t.areas} className="flex shrink-0 border-t border-line bg-side pb-[env(safe-area-inset-bottom)]">
      {button("calendar", t.title, () => onArea("calendar"), area === "calendar" && !tasks)}
      {button("tasks", t.tasks, onTasks, area === "calendar" && tasks)}
      {button("link", w.area, () => onArea("bookings"), area === "bookings", requests ? w.waitingCount(requests) : undefined)}
      {button("search", t.search, onSearch)}
      {button("settings", t.settings, () => onArea("settings"), area === "settings")}
    </nav>
  )
}

type HeaderProps = { title: string; view: View; count: number; /** The day of the month, on the button that leads to it. */ today: number; /** What needs a line of its own. */ children?: ReactNode; onMenu: () => void; onToday: () => void; onView: (view: View) => void }

export function PhoneHeader({ title, view, count, today, children, onMenu, onToday, onView }: HeaderProps) {
  const views = [...(view === "two" ? (["two"] as const) : []), "day", "days", "week", "month", "agenda"] as const
  return (
    <header className="flex flex-col gap-1.5 px-2 py-1.5">
      <div className="flex items-center gap-1">
        <button type="button" aria-label={t.sidebar} onClick={onMenu} className="icon-button"><Icon name="menu" /></button>
        <h1 className="min-w-0 flex-1 truncate text-xl font-semibold tracking-tight">{title}</h1>
        <button type="button" aria-label={t.today} onClick={onToday} className="icon-button">
          <span className="grid size-5.5 place-items-center rounded-md border-[1.5px] border-ink text-[11px] leading-none font-bold">{today}</span>
        </button>
        <span className="w-28 shrink-0"><Choice label={t.view} value={view} items={views.map((name) => ({ value: name, label: name === "days" ? t.days(count) : t[name] }))} onChange={(next) => onView(next as View)} /></span>
      </div>
      {children}
    </header>
  )
}

/** The sidebar, over the calendar. */
export const SideDrawer = ({ open, onClose, children }: { open: boolean; onClose: () => void; children: ReactNode }) => (
  <Drawer side="left" open={open} onOpenChange={(next) => !next && onClose()}>
    <DrawerBackdrop className="bg-scrim" />
    <DrawerContent aria-label={t.sidebar} className="flex h-full w-80 max-w-[86vw] flex-col bg-side pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] text-ink shadow-pop outline-0">{children}</DrawerContent>
  </Drawer>
)

/** The details of an event, from below. */
export const EventSheet = ({ open, onClose, children }: { open: boolean; onClose: () => void; children: ReactNode }) => (
  <Drawer open={open} onOpenChange={(next) => !next && onClose()}>
    <DrawerBackdrop className="bg-scrim" />
    <DrawerContent aria-label={t.details} initialFocus="content" className="sheet flex max-h-[86dvh] flex-col">
      <DrawerClose aria-label={t.close} className="icon-button absolute top-2 left-2 z-10"><Icon name="close" /></DrawerClose>
      <div className="min-h-0 flex-1 overflow-y-auto pb-[env(safe-area-inset-bottom)]">{children}</div>
    </DrawerContent>
  </Drawer>
)

/** Turns a quick sideways swipe into a step, back or ahead. */
export function useSwipe(onStep: (by: number) => void) {
  const from = useRef<{ x: number; y: number; at: number }>(undefined)
  return {
    onTouchStart: ({ touches, timeStamp }: TouchEvent) => {
      const { clientX: x, clientY: y } = touches[0]
      // The edges belong to the browser's own way back.
      from.current = touches.length === 1 && x > 24 && x < innerWidth - 24 ? { x, y, at: timeStamp } : undefined
    },
    onTouchEnd: ({ changedTouches, timeStamp }: TouchEvent) => {
      const start = from.current
      from.current = undefined
      if (!start || timeStamp - start.at > 600) return
      const [x, y] = [changedTouches[0].clientX - start.x, changedTouches[0].clientY - start.y]
      if (Math.abs(x) > 56 && Math.abs(x) > 2 * Math.abs(y)) onStep(x < 0 ? 1 : -1)
    },
  }
}
