import { Switch, SwitchThumb } from "@ui-sdk/react/switch"

export const Toggle = ({ label, checked, disabled, onChange }: { label?: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) => (
  <Switch aria-label={label} checked={checked} disabled={disabled} onCheckedChange={onChange} className="flex h-5 w-8.5 shrink-0 cursor-pointer items-center rounded-full bg-edge data-disabled:cursor-default data-disabled:opacity-50 p-0.5 transition-colors data-checked:bg-ink">
    <SwitchThumb className="size-4 rounded-full bg-paper transition-transform data-checked:translate-x-3.5" />
  </Switch>
)
