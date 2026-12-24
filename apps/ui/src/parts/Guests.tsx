import { Autocomplete, AutocompleteContent, AutocompleteInput, AutocompleteItem, AutocompleteList } from "@ui-sdk/react/autocomplete"
import { useRef, useState } from "react"
import type { Answer, Guest } from "../core"
import { type Contact, countAnswers, nameOfGuest, readGuests } from "../guests"
import { t } from "../i18n"
import { Icon, type IconName } from "./icons"

const SIGNS: Record<Answer, IconName> = { accepted: "check", tentative: "question", declined: "close", open: "clock" }
export const summaryOf = (guests: Guest[]) => countAnswers(guests).map(([answer, n]) => t.answerCount[answer](n)).join(", ")

const Sign = ({ answer }: { answer: Answer }) => <span role="img" aria-label={t.answers[answer]} title={t.answers[answer]} className={answer === "accepted" ? "" : "text-mute"}><Icon name={SIGNS[answer]} /></span>

export function GuestList({ guests }: { guests: Guest[] }) {
  return (
    <ul aria-label={t.guests} className="mt-1 flex max-h-32 flex-col gap-1 overflow-y-auto">
      {guests.map((guest) => (
        <li key={guest.email} title={guest.email} className="flex min-w-0 items-center gap-2">
          <Sign answer={guest.answer} />
          <span className="truncate">{nameOfGuest(guest)}</span>
          {guest.optional && <span className="text-mute">{t.optional}</span>}
        </li>
      ))}
    </ul>
  )
}

export function AnswerButtons({ value, onAnswer }: { value: Answer; onAnswer: (answer: Answer) => void }) {
  return (
    <div role="group" aria-label={t.yourAnswer} className="flex flex-wrap gap-1.5">
      {(["accepted", "tentative", "declined"] as const).map((answer) => (
        <button key={answer} type="button" aria-pressed={value === answer} onClick={() => value !== answer && onAnswer(answer)} data-color="blue" className="button h-8 rounded-full border border-edge/60 px-3.5 aria-pressed:border-transparent aria-pressed:bg-(--tint) aria-pressed:text-(--tone)">
          {value === answer && <Icon name="check" />}{t.respond[answer]}
        </button>
      ))}
    </div>
  )
}

type Props = {
  guests: Guest[]
  /** Sends the invitations, so it cannot be a guest. */
  account?: string
  contacts: Contact[]
  text: string
  onText: (text: string) => void
  onChange: (guests: Guest[]) => void
  /** The user is done typing, but some of it is no address. */
  onStuck: () => void
}

export function GuestField({ guests, account, contacts, text, onText, onChange, onStuck }: Props) {
  const [open, setOpen] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  const taken = new Set([account?.toLowerCase(), ...guests.map((guest) => guest.email)])
  function add(text: string) {
    const { found, rest } = readGuests(text)
    const fresh = new Map(found.filter(({ email }) => !taken.has(email)).map((one) => [one.email, one]))
    if (fresh.size) onChange([...guests, ...[...fresh.values()].map(({ email, name }) => ({ email, name: name || (contacts.find((known) => known.email === email)?.name ?? ""), optional: false, answer: "open" as const }))])
    onText(rest)
    return rest
  }
  const finish = (text: string) => void (add(text) && onStuck())
  const matching = (text: string) => {
    const typed = text.trim().toLowerCase()
    return typed ? contacts.filter(({ email, name }) => !taken.has(email) && `${name} ${email}`.toLowerCase().includes(typed)) : []
  }
  const matches = matching(text)
  /** Typing asks to open before the new text is shown. An empty popup would swallow the click that closes the editor. */
  const latest = useRef(text)
  latest.current = text
  function type(next: string) {
    latest.current = next
    if (!matching(next).length) setOpen(false)
    onText(next)
  }
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Autocomplete
        filter={false}
        open={open}
        onOpenChange={(next, details) => (next && !matching(latest.current).length ? details.cancel() : setOpen(next))}
        value={text}
        onValueChange={(next, { reason }) => (reason === "item-press" || (/[,;]\s*$/.test(next) && next.split('"').length % 2) ? add(next) : type(next))}
        onSubmit={(value, { event }) => {
          if (!value.trim() || !event) return
          event.preventDefault()
          finish(value)
        }}
      >
        <AutocompleteInput ref={input} aria-label={t.addGuest} placeholder={t.addGuest} autoComplete="off" spellCheck={false} data-commit="" onBlur={(event) => event.currentTarget !== document.activeElement && finish(text)} className="field" />
          <AutocompleteContent className="popup z-30 max-h-56 w-(--anchor-width) overflow-y-auto p-1">
            <AutocompleteList aria-label={t.guests}>
              {matches.map((one) => (
                <AutocompleteItem key={one.email} value={one.email} label={one.email} className="flex cursor-pointer flex-col rounded-[7px] px-2 py-1 data-highlighted:bg-hover">
                  <span className="truncate">{nameOfGuest(one)}</span>
                  {one.name && <span className="truncate text-xs text-mute">{one.email}</span>}
                </AutocompleteItem>
              ))}
            </AutocompleteList>
          </AutocompleteContent>
      </Autocomplete>
      {guests.length > 0 && (
        <ul aria-label={t.guests} className="flex max-h-34 flex-col overflow-y-auto">
          {guests.map((guest) => (
            <li key={guest.email} title={guest.email} className="flex items-center gap-2 pl-2">
              <Sign answer={guest.answer} />
              <span className="min-w-0 flex-1 truncate">{nameOfGuest(guest)}</span>
              <button
                type="button" aria-label={t.attendance(nameOfGuest(guest), guest.optional)} title={t.switchAttendance(guest.optional)}
                onClick={() => onChange(guests.map((other) => (other === guest ? { ...guest, optional: !guest.optional } : other)))} className="button h-6.5 px-1.5 font-normal text-mute"
              >{guest.optional ? t.optional : t.required}</button>
              <button type="button" aria-label={t.removeGuest(nameOfGuest(guest))} title={t.removeGuest(nameOfGuest(guest))} onClick={() => {
                input.current?.focus()
                onChange(guests.filter((other) => other !== guest))
              }} className="icon-button size-6.5"><Icon name="close" /></button>
            </li>
          ))}
        </ul>
      )}
      {guests.some((guest) => guest.answer !== "open") && <p className="px-2 text-mute">{summaryOf(guests)}</p>}
    </div>
  )
}
