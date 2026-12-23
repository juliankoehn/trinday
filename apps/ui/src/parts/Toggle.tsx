import { Switch, SwitchThumb } from "@ui-sdk/react/switch"

export const Toggle = ({ label, checked, onChange }: { label?: string; checked: boolean; onChange: (on: boolean) => void }) => (
  <Switch aria-label={label} checked={checked} onCheckedChange={onChange} className="flex h-5 w-8.5 shrink-0 cursor-pointer items-center rounded-full bg-edge p-0.5 transition-colors data-checked:bg-ink">
    <SwitchThumb className="size-4 rounded-full bg-paper transition-transform data-checked:translate-x-3.5" />
  </Switch>
)
