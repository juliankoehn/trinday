import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from "@ui-sdk/react/menu"
import type { ComponentProps, MouseEvent, ReactNode } from "react"
import { t } from "../i18n"
import { COLORS } from "./ColorPicker"
import { Icon, type IconName } from "./icons"

export type MenuEntry = { id: string; label: string; icon?: IconName; keys?: string; danger?: boolean; run: () => void } | "line"
type Props = {
  entries: MenuEntry[]
  /** Shows the colours, with this one chosen. */
  color?: { value: string | null; onChange: (color: string | null) => void }
  onOpen: (event: MouseEvent) => void
  children: ReactNode
} & Omit<ComponentProps<"div">, "color" | "children">

/** The area answers to a right click. What it hit decides the entries. */
export function EventMenu({ entries, color, onOpen, children, ...area }: Props) {
  return (
    <Menu onAction={(id) => entries.find((entry) => entry !== "line" && entry.id === id && (setTimeout(entry.run), true))}>
      <MenuContextTrigger render={<div {...area} onContextMenuCapture={onOpen} />}>{children}</MenuContextTrigger>
      <MenuContent aria-label={t.actions} className="popup z-30 min-w-56 p-1 outline-0">
        {entries.map((entry, i) =>
          entry === "line" ? <MenuSeparator key={i} className="mx-2 my-1 h-px bg-line" /> : (
            <MenuItem key={entry.id} value={entry.id} className={`flex h-8 cursor-pointer phone:h-11 items-center gap-2.5 rounded-[7px] px-2.5 outline-0 data-highlighted:bg-hover ${entry.danger ? "text-danger" : ""}`}>
              {entry.icon ? <Icon name={entry.icon} /> : <span className="size-4" />}
              <span className="flex-1">{entry.label}</span>
              {entry.keys && <kbd className="font-sans text-xs text-mute phone:hidden">{entry.keys}</kbd>}
            </MenuItem>
          ),
        )}
        {color && (
          <MenuRadioGroup aria-label={t.color} value={color.value ?? "none"} onValueChange={(next) => color.onChange(next === "none" ? null : next)} className="mt-1 flex justify-between gap-1.5 border-t border-line px-2.5 pt-2.5 pb-2">
            {["none", ...COLORS].map((name) => {
              const label = name === "none" ? t.calendarColor : t.colors[name as keyof typeof t.colors]
              return (
                <MenuRadioItem key={name} value={name} aria-label={label} title={label} data-color={name} className={`grid size-5.5 cursor-pointer place-items-center rounded-full outline-0 data-highlighted:outline-2 data-highlighted:outline-offset-2 data-highlighted:outline-ink ${name === "none" ? "border border-mute" : "bg-(--tone) text-paper"}`}>
                  {(color.value ?? "none") === name && <Icon name="check" />}
                </MenuRadioItem>
              )
            })}
          </MenuRadioGroup>
        )}
      </MenuContent>
    </Menu>
  )
}
