import { Menu, MenuContent, MenuContextTrigger, MenuItem, MenuSeparator } from "@ui-sdk/react/menu"
import type { ComponentProps, MouseEvent, ReactNode } from "react"
import { t } from "../i18n"
import { ColorPicker } from "./ColorPicker"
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
            <MenuItem key={entry.id} value={entry.id} className={`flex h-8 cursor-pointer items-center gap-2.5 rounded-[7px] px-2.5 outline-0 data-highlighted:bg-hover ${entry.danger ? "text-danger" : ""}`}>
              {entry.icon ? <Icon name={entry.icon} /> : <span className="size-4" />}
              <span className="flex-1">{entry.label}</span>
              {entry.keys && <kbd className="font-sans text-xs text-mute">{entry.keys}</kbd>}
            </MenuItem>
          ),
        )}
        {color && (
          <div className="mt-1 border-t border-line px-2.5 pt-2.5 pb-2"><ColorPicker value={color.value} onChange={color.onChange} canClear /></div>
        )}
      </MenuContent>
    </Menu>
  )
}
