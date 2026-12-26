import { useRef } from "react"
import { flushSync } from "react-dom"
import type { Companion } from "../booking/api"
import { w } from "../booking/words"
import { Icon } from "../parts/icons"

export const field = "h-10 w-full rounded-[9px] border border-edge/60 bg-paper px-3 focus-visible:border-ink focus-visible:outline-0 aria-invalid:border-danger"
export const isEmail = (text: string) => /^\S+@\S+\.\S+$/.test(text.trim())
export const inLine = (text: string) => text.trim().replace(/\s+/g, " ")

export type Brought = Companion & { id: string }
export const toBrought = (all: Companion[]): Brought[] => all.map((one) => ({ ...one, id: crypto.randomUUID() }))
/** Rows nobody wrote in do not count. */
export const filled = (rows: Brought[]) => rows.filter(({ name, email }) => name.trim() || email.trim())
export const asSent = (all: Brought[]): Companion[] => all.map(({ name, email }) => ({ name: inLine(name), email: email.trim() }))

/** The first field that is missing or wrong, and what to say. `guest` is there anyway. */
export function wrongCompanion(all: Brought[], guest: string): [string, string] | undefined {
  const mine = guest.trim().toLowerCase()
  const mails = all.map(({ email }) => email.trim().toLowerCase())
  for (const [i, one] of all.entries()) {
    if (!one.name.trim()) return [`name-${one.id}`, w.companionName]
    if (!isEmail(one.email)) return [`email-${one.id}`, w.emailWrong]
    if (mails[i] === mine || mails.indexOf(mails[i]) < i) return [`email-${one.id}`, w.companionTwice]
  }
}

/** Who else comes along. */
export function Companions({ all, most, wrong, onChange }: { all: Brought[]; most: number; wrong?: string; onChange: (all: Brought[]) => void }) {
  const add = useRef<HTMLButtonElement>(null)
  const remove = (id: string) => {
    flushSync(() => onChange(all.filter((one) => one.id !== id)))
    add.current?.focus()
  }
  const change = (id: string, part: Partial<Companion>) => onChange(all.map((one) => (one.id === id ? { ...one, ...part } : one)))
  return (
    <fieldset className="mb-4">
      <legend className="mb-1 font-medium">{w.optional(w.companions)}</legend>
      <ul>
        {all.map(({ id, name, email }, i) => (
          <li key={id} className="mb-2 flex items-start gap-1.5">
            <span className="grid min-w-0 flex-1 gap-1.5 @sm:grid-cols-2">
              <input name={`name-${id}`} aria-label={w.nameOf(i + 1)} placeholder={w.yourName} autoFocus={!name && !email} autoComplete="off" aria-invalid={wrong === `name-${id}`} value={name} maxLength={100} onChange={(event) => change(id, { name: event.target.value })} className={field} />
              <input name={`email-${id}`} aria-label={w.emailOf(i + 1)} placeholder={w.yourEmail} type="email" autoComplete="off" aria-invalid={wrong === `email-${id}`} value={email} maxLength={254} onChange={(event) => change(id, { email: event.target.value })} className={field} />
            </span>
            <button type="button" aria-label={w.removeCompanion(i + 1)} title={w.removeCompanion(i + 1)} onClick={() => remove(id)} className="icon-button size-10"><Icon name="close" /></button>
          </li>
        ))}
      </ul>
      {all.length < most && <button ref={add} type="button" onClick={() => onChange([...all, { id: crypto.randomUUID(), name: "", email: "" }])} className="button bg-side"><Icon name="plus" />{w.addCompanion}</button>}
    </fieldset>
  )
}
