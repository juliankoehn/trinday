import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox"
import type { ReactNode } from "react"
import { Icon } from "./icons"

type Props = { label: string; checked: boolean; disabled?: boolean; onChange: () => void; children: ReactNode }

/** A line of a list to choose several from. */
export const Tick = ({ label, checked, disabled, onChange, children }: Props) => (
  <label className="-mx-1.5 flex min-h-8 cursor-pointer items-center gap-2.5 rounded-[7px] px-1.5 hover:bg-hover phone:min-h-11">
    <Checkbox aria-label={label} disabled={disabled} checked={checked} onCheckedChange={onChange} className="grid size-4.5 shrink-0 cursor-pointer place-items-center rounded-[5px] border-[1.6px] border-edge data-checked:border-ink data-checked:bg-ink data-checked:text-paper [&_svg]:size-3">
      <CheckboxIndicator><Icon name="check" /></CheckboxIndicator>
    </Checkbox>
    {children}
  </label>
)
