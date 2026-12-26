import { PLACE_SIGNS } from "../booking/places"
import { Sign, type SignName } from "../parts/brands"
import { Icon } from "../parts/icons"
import { useCallback, useEffect, useRef, useState } from "react"
import { flushSync } from "react-dom"
import type { Choices, Companion, Place, Question, Shown, Visitor } from "../booking/api"
import { hasPostcode } from "../booking/draft"
import { inTz, longDay, w } from "../booking/words"
import { formatTime, lang, locale } from "../i18n"
import { cityOf } from "../zones"
import { type Free, PublicError, type Range, type Trouble, type Where } from "./api"
import { Slots } from "./Slots"
import { Fact, Heading } from "./Summary"
import type { linkTo } from "./way"

export { Heading }
const ownZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone
export const troubleText = (kind: Trouble) => ({ notFound: w.notFoundText, taken: w.taken, refused: w.failed, tooMany: w.tooMany, invalid: w.failed, unreachable: w.unreachable })[kind]
export const kindOf = (error: unknown): Trouble => (error instanceof PublicError ? error.kind : "unreachable")

const field = "h-10 w-full rounded-[9px] border border-edge/60 bg-paper px-3 focus-visible:border-ink focus-visible:outline-0 aria-invalid:border-danger"
const isPhone = (text: string) => text.length <= 40 && /^[\d+ ()/.-]*$/.test(text) && text.replace(/\D/g, "").length >= 5
const isEmail = (text: string) => /^\S+@\S+\.\S+$/.test(text.trim())
const isNumber = (text: string) => /^[+-]?\d+([.,]\d+)?$/.test(text)

/** What is wrong with an answer, if anything. */
export function wrongAnswer({ kind, required }: Question, given: string[]) {
  const text = given.join("").trim()
  if (!text) return required ? "missing" : undefined
  return (kind === "phone" && !isPhone(text)) || (kind === "number" && !isNumber(text)) ? "invalid" : undefined
}

export const placeName = ({ kind, text }: Place) => (kind === "address" ? text : w.placeShown[kind])
/** Several links look the same as long as they are not shown. */
const numbered = (place: Place, places: Place[]) => {
  const alike = places.filter((one) => placeName(one) === placeName(place))
  return alike.length > 1 ? `${placeName(place)} (${alike.indexOf(place) + 1})` : placeName(place)
}
/** Pasted text can bring tabs and line breaks. */
const inLine = (text: string) => text.trim().replace(/\s+/g, " ")
/** The server takes no more in one booking. */
const MOST_ANSWERS = 10_000

type Props = {
  /** Must stay the same between renders. */
  load: (range: Range, minutes?: number, where?: Where) => Promise<Free>
  start?: string
  /** Picked before the page was loaded again. */
  length?: number
  onStart: (start: string, minutes?: number) => void
  /** From the form to the times. */
  onBack: () => void
  /** Without it this is only a preview. */
  onBook?: (visitor: Visitor, choices: Choices, /** As far as it is known before booking. */ where: string) => Promise<void>
  /** Counts more than what is loaded. */
  about?: { name: string; offer: Shown }
  host?: ReturnType<typeof linkTo>
  onTitle?: (title: string) => void
}

/** Picks a time and asks for everything that is needed to book it. */
export function Picker({ load, start, length, onStart, onBack, onBook, about: given, host, onTitle }: Props) {
  const [loaded, setLoaded] = useState<{ name: string; offer: Shown }>()
  const about = given ?? loaded
  const [tz, setTz] = useState(ownZone)
  const [picked, setPicked] = useState(length)
  const [wrong, setWrong] = useState<string>()
  const [round, setRound] = useState(0)
  const [notice, setNotice] = useState<string>()
  // Outlives the form, so nothing has to be typed twice when a time is taken.
  const [visitor, setVisitor] = useState({ name: "", email: "", notes: "" })
  const [placeId, setPlaceId] = useState<string>()
  const [detail, setDetail] = useState("")
  /** What the times are for, once the place decides about them. */
  const [where, setWhere] = useState<Where>()
  const [reach, setReach] = useState<Free["reach"]>()
  const [nobody, setNobody] = useState(false)
  const [privacy, setPrivacy] = useState<string>()
  const [answers, setAnswers] = useState<Record<string, string[]>>({})
  const [companions, setCompanions] = useState<(Companion & { id: string })[]>([])
  const [busy, setBusy] = useState(false)
  const head = useRef<HTMLHeadingElement>(null)
  const form = useRef<HTMLFormElement>(null)
  const offer = about?.offer
  const minutes = picked && offer?.lengths.includes(picked) ? picked : undefined
  // In the preview a place can be gone again.
  const asked = where && offer?.places.some(({ id }) => id === where.place) ? where : undefined
  const latest = useRef(0)
  const slots = useCallback(
    async (range: Range) => {
      const turn = ++latest.current
      const { slots, reach, nobody, privacy = {}, ...rest } = await load(range, minutes, asked).catch((error) => {
        // The host may have taken this length or place away.
        if (kindOf(error) === "invalid" && turn === latest.current) {
          setPicked(undefined)
          setWhere(undefined)
          setLoaded(undefined)
        }
        throw error
      })
      // An answer about another place can come late.
      if (turn === latest.current) {
        setLoaded(rest)
        setReach(reach)
        setNobody(Boolean(nobody))
        setPrivacy(privacy[lang] ?? privacy.en ?? Object.values(privacy)[0])
      }
      return slots
    },
    [load, minutes, asked],
  )
  const preview = !onBook
  useEffect(() => {
    if (!preview) head.current?.focus()
  }, [start])
  const title = about && `${about.offer.title}, ${about.name}`
  useEffect(() => {
    if (title) onTitle?.(title)
  }, [title])

  const places = offer?.places ?? []
  const place = places.length === 1 ? places[0] : places.find(({ id }) => id === placeId)
  const asksFirst = offer?.travel && (places.length > 1 || place?.kind === "guest")
  const settled = asksFirst && asked && asked.place === place?.id
  /** The host may allow fewer by now. */
  const rows = companions.slice(0, offer?.companions ?? 0)
  const brought = rows.filter(({ name, email }) => name.trim() || email.trim())
  const asksDetail = place?.kind === "phone" || place?.kind === "guest"

  function lookFrom() {
    const found = !place ? ["place", w.placeMissing] : place.kind === "guest" && !hasPostcode(detail) ? ["detail", detail.trim() ? w.addressUnknown : w.addressMissing] : place.kind === "guest" && detail.includes("://") ? ["detail", w.addressLink] : undefined
    setWrong(found?.[0])
    setNotice(found?.[1])
    if (found) return form.current?.querySelector<HTMLElement>(`[name="${found[0]}"]`)?.focus()
    setReach(undefined)
    setWhere({ place: place!.id, ...(place!.kind === "guest" && { detail: inLine(detail) }) })
  }
  /** The first thing that is missing or wrong, by the name of its field. */
  function problem(): [string, string] | undefined {
    if (!visitor.name.trim()) return ["name", w.nameMissing]
    if (!isEmail(visitor.email)) return ["email", w.emailWrong]
    if (places.length > 1 && !place) return ["place", w.placeMissing]
    if (place?.kind === "phone" && !isPhone(detail.trim() || "x")) return ["detail", w.phoneWrong]
    if (place?.kind === "guest" && !detail.trim()) return ["detail", w.addressMissing]
    if (place?.kind === "guest" && offer!.travel && !hasPostcode(detail)) return ["detail", w.addressUnknown]
    if (place?.kind === "guest" && detail.includes("://")) return ["detail", w.addressLink]
    for (const question of offer!.questions) {
      const what = wrongAnswer(question, answers[question.id] ?? [])
      if (what) return [question.id, what === "missing" ? w.answerMissing(question.label) : w.answerWrong(question.label)]
    }
    const long = offer!.questions.filter(({ kind }) => kind === "long").map(({ id }) => id)
    if (long.length && Object.values(answers).flat().join(", ").length > MOST_ANSWERS) return [long[0], w.answersLong]
    const mine = visitor.email.trim().toLowerCase()
    const mails = brought.map(({ email }) => email.trim().toLowerCase())
    for (const [i, one] of brought.entries()) {
      if (!one.name.trim()) return [`name-${one.id}`, w.companionName]
      if (!isEmail(one.email)) return [`email-${one.id}`, w.emailWrong]
      if (mails[i] === mine || mails.indexOf(mails[i]) < i) return [`email-${one.id}`, w.companionTwice]
    }
    if (offer!.notes === "required" && !visitor.notes.trim()) return ["notes", w.messageMissing]
  }
  async function book() {
    const found = problem()
    setWrong(found?.[0])
    if (found) {
      setNotice(found[1])
      return form.current?.querySelector<HTMLElement>(`[name="${found[0]}"]`)?.focus()
    }
    if (!onBook) return setNotice(w.previewBook)
    setBusy(true)
    setNotice(undefined)
    try {
      await onBook(
        { name: visitor.name.trim(), email: visitor.email.trim(), notes: offer!.notes === "no" ? "" : visitor.notes.trim(), tz, lang: locale },
        {
          minutes: minutes ?? offer!.minutes, ...(place && { place: place.id }), ...(asksDetail && { detail: inLine(detail) }),
          answers: Object.fromEntries(offer!.questions.map(({ id, kind }): [string, string[]] => [id, (answers[id] ?? []).map((text) => (kind === "long" ? text.trim() : inLine(text))).filter(Boolean)]).filter(([, texts]) => texts.length)),
          ...(brought.length > 0 && { companions: brought.map(({ name, email }) => ({ name: inLine(name), email: email.trim() })) }),
        },
        asksDetail ? inLine(detail) : place?.text ?? "",
      )
    } catch (error) {
      const kind = kindOf(error)
      setNotice(kind === "invalid" ? w.checkInput : kind === "unreachable" ? w.noAnswer : kind === "refused" ? w.enough : troubleText(kind))
      // What was asked for may have changed since the page was opened.
      if (kind === "taken") onBack()
      if (kind === "taken" || kind === "invalid") setRound(round + 1)
      setBusy(false)
    }
  }
  const text = (name: "name" | "email", label: string, more: object) => (
    <label className="mb-4 block"><span className="mb-1 block font-medium">{label}</span><input name={name} autoComplete={name} required aria-invalid={wrong === name} value={visitor[name]} onChange={(event) => setVisitor({ ...visitor, [name]: event.target.value })} className={field} {...more} /></label>
  )
  const choosePlace = places.length > 1 && (
    <fieldset className="mb-4">
      <legend className="mb-1 font-medium">{w.whichPlace}</legend>
      {places.map((one) => (
        <Pickable key={one.id} type="radio" name="place" checked={place?.id === one.id} sign={PLACE_SIGNS[one.kind]} label={numbered(one, places)} onChange={() => {
          setPlaceId(one.id)
          setDetail("")
        }} />
      ))}
    </fieldset>
  )
  const askDetail = ({ kind }: Place) => (
    <label className="mb-4 block">
      <span className="mb-1 block font-medium">{kind === "phone" ? w.yourPhone : w.yourAddress}</span>
      <input name="detail" type={kind === "phone" ? "tel" : "text"} autoComplete={kind === "phone" ? "tel" : "street-address"} placeholder={kind === "guest" && offer?.travel ? w.homeHint : undefined} required aria-invalid={wrong === "detail"} value={detail} maxLength={kind === "phone" ? 40 : 500} onChange={(event) => setDetail(event.target.value)} className={field} />
    </label>
  )
  return (
    <div className="grid gap-8 @3xl:grid-cols-[15rem_minmax(0,1fr)]">
      <header>
        {about && offer && (
          <>
            {host ? <a {...host} className="mb-1 inline-block rounded-sm text-mute hover:text-ink">{about.name}</a> : <p className="mb-1 text-mute">{about.name}</p>}
            <Heading>{offer.title}</Heading>
            <ul className="mt-4 flex flex-col gap-2">
              <Fact icon="clock">
                {offer.lengths.length > 1 && !start ? (
                  <span role="group" aria-label={w.pickLength} className="-mt-1 flex flex-wrap gap-1.5">
                    {offer.lengths.map((n) => <button key={n} type="button" aria-pressed={(minutes ?? offer.minutes) === n} onClick={() => setPicked(n)} className="h-8 rounded-[7px] border border-edge/60 px-2.5 hover:border-ink aria-pressed:border-ink aria-pressed:bg-brand aria-pressed:text-on-brand phone:h-10">{w.minutes(n)}</button>)}
                  </span>
                ) : w.minutes(minutes ?? offer.minutes)}
              </Fact>
              {settled ? (
                <Fact icon={PLACE_SIGNS[place!.kind]}>
                  {asked.detail ?? numbered(place!, places)}
                  {!start && <button type="button" onClick={() => setWhere(undefined)} className="mt-0.5 block text-mute underline hover:text-ink">{w.otherPlace}</button>}
                </Fact>
              ) : places.length > 1 ? <Fact icon="pin">{w.placeChoice(places.length)}</Fact> : place && <Fact icon={PLACE_SIGNS[place.kind]}>{placeName(place)}</Fact>}
              {offer.confirm && <Fact icon="check">{w.needsYes(about.name)}</Fact>}
              {start && <Fact icon="calendar"><strong className="font-semibold">{longDay(inTz(start, tz))}<br />{formatTime(inTz(start, tz))} <span className="font-normal text-mute">({cityOf(tz)})</span></strong></Fact>}
            </ul>
            {offer.description && <p className="mt-4 leading-relaxed whitespace-pre-wrap wrap-anywhere text-mute">{offer.description}</p>}
          </>
        )}
      </header>
      <div className="@container min-w-0">
        {notice && !start && <p role="alert" className="mb-4 text-danger">{notice}</p>}
        {asksFirst && !settled && !start ? (
          <form
            ref={form} noValidate className="max-w-100"
            onSubmit={(event) => {
              event.preventDefault()
              lookFrom()
            }}
          >
            <p className="mb-4 leading-relaxed">{w.placeFirst}</p>
            {choosePlace}
            {place?.kind === "guest" && askDetail(place)}
            <button type="submit" className="button primary h-10 px-5">{w.showTimes}</button>
          </form>
        ) : <div hidden={start !== undefined}>
          {(reach === "far" || reach === "unknown") && <p role="status" className="mb-4">{reach === "far" ? w.tooFar(about?.name ?? "") : w.addressUnknown}</p>}
          {nobody && <p role="status">{w.nobody}</p>}
          {/* Hidden instead of gone, because in the preview it can change with what is typed. */}
          <div hidden={nobody}>
            <Slots
              tz={tz} onTz={setTz} load={slots} round={round}
              onPick={(slot) => {
                setNotice(undefined)
                onStart(slot, minutes)
              }}
            />
          </div>
        </div>}
        {start && about && offer && (
          <form
            ref={form} noValidate className="max-w-100"
            onSubmit={(event) => {
              event.preventDefault()
              if (!busy) void book()
            }}
          >
            <h2 ref={head} tabIndex={-1} className="sr-only">{`${longDay(inTz(start, tz))}, ${formatTime(inTz(start, tz))}`}</h2>
            {text("name", w.yourName, { maxLength: 100 })}
            {text("email", w.yourEmail, { type: "email", maxLength: 254 })}
            {!settled && choosePlace}
            {asksDetail && !(settled && place.kind === "guest") && askDetail(place)}
            {offer.questions.map((question) => <Answer key={question.id} question={question} invalid={wrong === question.id} value={answers[question.id] ?? []} onChange={(value) => setAnswers((now) => ({ ...now, [question.id]: value }))} />)}
            {(offer.companions ?? 0) > 0 && <Companions all={rows} most={offer.companions!} wrong={wrong} onChange={setCompanions} />}
            {offer.notes !== "no" && <label className="block"><span className="mb-1 block font-medium">{offer.notes === "required" ? w.messageNeeded : w.message}</span><textarea name="notes" rows={4} required={offer.notes === "required"} aria-invalid={wrong === "notes"} value={visitor.notes} maxLength={2000} onChange={(event) => setVisitor({ ...visitor, notes: event.target.value })} className={`${field} h-auto resize-none py-2`} /></label>}
            {notice && <p role="alert" className="mt-3 text-danger">{notice}</p>}
            <div className="mt-5 flex gap-2">
              <button type="button" onClick={onBack} className="button h-10">{w.back}</button>
              <button type="submit" disabled={busy} className="button primary h-10 px-5">{busy ? w.booking : offer.confirm ? w.ask : w.book}</button>
            </div>
            {privacy && <p className="mt-4 text-mute">{w.privacyNote} <a href={privacy} target="_blank" rel="noopener noreferrer" className="underline underline-offset-2 hover:text-ink">{w.privacyLink}</a></p>}
          </form>
        )}
      </div>
    </div>
  )
}

type Brought = Companion & { id: string }
/** Who else comes along. */
function Companions({ all, most, wrong, onChange }: { all: Brought[]; most: number; wrong?: string; onChange: (all: Brought[]) => void }) {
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

const Pickable = ({ label, sign, ...input }: { sign?: SignName; type: "radio" | "checkbox"; name: string; label: string; checked: boolean; required?: boolean; "aria-invalid"?: boolean; onChange: () => void }) => (
  <label className="flex min-h-9 cursor-pointer items-center gap-2.5 py-1 wrap-anywhere phone:min-h-11"><input {...input} className="size-4 shrink-0 accent-ink" />{sign && <Sign name={sign} />}{label}</label>
)

/** More than these are a list to open. */
const SHOWN_OPTIONS = 7

function Answer({ question, value, invalid, onChange }: { question: Question; value: string[]; invalid: boolean; onChange: (value: string[]) => void }) {
  const { id, label, hint, kind, required, options } = question
  const name = required ? label : w.optional(label)
  const help = hint && <span className="mt-1 block text-mute wrap-anywhere">{hint}</span>
  const input = { name: id, required, "aria-invalid": invalid }
  if (kind === "check") return <div className="mb-4"><Pickable type="checkbox" {...input} label={name} checked={value.length > 0} onChange={() => onChange(value.length ? [] : ["✓"])} />{help}</div>
  if (kind === "many" || (kind === "one" && options.length <= SHOWN_OPTIONS)) {
    return (
      <fieldset className="mb-4">
        <legend className="mb-1 font-medium wrap-anywhere">{name}</legend>
        {options.map((option) => {
          const checked = value.includes(option)
          // In the order of the options, whatever was picked first.
          return <Pickable key={option} type={kind === "one" ? "radio" : "checkbox"} name={id} aria-invalid={invalid} label={option} checked={checked} onChange={() => onChange(kind === "one" ? [option] : options.filter((one) => (one === option ? !checked : value.includes(one))))} />
        })}
        {help}
      </fieldset>
    )
  }
  const set = (event: { target: { value: string } }) => onChange(event.target.value ? [event.target.value] : [])
  return (
    <label className="mb-4 block">
      <span className="mb-1 block font-medium wrap-anywhere">{name}</span>
      {kind === "one" ? (
        <select {...input} value={value[0] ?? ""} onChange={set} className={field}><option value="">{w.pickOne}</option>{options.map((option) => <option key={option}>{option}</option>)}</select>
      ) : kind === "long" ? (
        <textarea {...input} rows={4} maxLength={4000} value={value[0] ?? ""} onChange={set} className={`${field} h-auto resize-none py-2`} />
      ) : (
        <input {...input} type={kind === "date" ? "date" : kind === "phone" ? "tel" : "text"} inputMode={kind === "number" ? "decimal" : undefined} maxLength={kind === "short" ? 500 : 40} value={value[0] ?? ""} onChange={set} className={field} />
      )}
      {help}
    </label>
  )
}
