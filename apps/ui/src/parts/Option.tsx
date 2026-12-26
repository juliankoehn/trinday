import { Radio, RadioIndicator } from "@ui-sdk/react/radio"
import type { ReactNode } from "react"

/** One of several to pick from, with room to say what it means. Goes into a `RadioGroup`. */
export const Option = ({ value, name, text, disabled, children }: { value: string; name: string; text?: ReactNode; disabled?: boolean; /** Instead of only the name. */ children?: ReactNode }) => (
  <label className={`flex items-start gap-3 rounded-xl border border-line p-3 has-data-checked:border-ink ${disabled ? "" : "cursor-pointer hover:border-edge"}`}>
    <Radio value={value} disabled={disabled} aria-label={name} className="mt-0.5 grid size-4 shrink-0 place-items-center rounded-full border border-edge data-checked:border-ink data-checked:bg-ink data-disabled:border-line data-disabled:bg-hover">
      <RadioIndicator className="size-1.5 rounded-full bg-paper" />
    </Radio>
    <span className="min-w-0 flex-1"><span className={`block font-medium ${disabled ? "text-mute" : ""}`}>{children ?? name}</span>{text && <span className="block leading-relaxed text-mute">{text}</span>}</span>
  </label>
)
