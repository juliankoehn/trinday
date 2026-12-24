import type { ReactNode } from "react"

/** A group of settings with what it is about on top. */
export const Panel = ({ title, text, action, children }: { title: string; text: string; action?: ReactNode; children: ReactNode }) => (
  <section aria-label={title} className="mt-4 overflow-hidden rounded-xl border border-line">
    <header className="flex items-center gap-4 border-b border-line bg-side px-5 py-3.5 phone:flex-col phone:items-start phone:gap-3 phone:px-4">
      <div className="min-w-0 flex-1">
        <h3 className="font-semibold">{title}</h3>
        <p className="leading-relaxed text-mute">{text}</p>
      </div>
      {action}
    </header>
    {children}
  </section>
)
