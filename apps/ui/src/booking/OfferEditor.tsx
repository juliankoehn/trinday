import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog"
import { useEffect, useState } from "react"
import type { Calendar } from "../api"
import { type Call, MAKERS } from "../calls"
import { Icon, type IconName } from "../parts/icons"
import { Toggle } from "../parts/Toggle"
import { OFFER_SECTIONS, type OfferSection, pathOf, useGuard } from "../route"
import type { Offer } from "./api"
import { type Part, siteOf } from "./Bookings"
import { cleaned, newOffer, problemOf, same, scheduleOf } from "./draft"
import { After, Form, Limits, type SectionProps, SetUp, Times } from "./OfferSections"
import { Preview } from "./Preview"
import { turnOf } from "./team"
import { WhoSection } from "./WhoSection"
import { copyLink, w } from "./words"

const ICONS: Record<OfferSection, IconName> = { setup: "settings", times: "clock", form: "notes", after: "check", limits: "lock" }
const PAGES: Record<OfferSection, (props: SectionProps) => React.ReactNode> = { setup: SetUp, times: Times, form: Form, after: After, limits: Limits }

/** On a phone the pages stand in a row that is wider than the screen. */
const reveal = (tab: HTMLElement | null) => tab?.scrollIntoView?.({ block: "nearest", inline: "center" })

/** One booking type on several pages, which are saved together, next to what guests see. */
export function OfferEditor(part: Part & { section: OfferSection; /** Before its address changes. */ onCreated: (id: string) => void }) {
  const { setup, state, home, run, item, section, onItem, onGo, onMessage, confirm, onCreated } = part
  const page = setup.page!
  const calendars = [...state.calendars.values()].filter((one) => !one.readOnly)
  const makes = (call: Call, calendar?: Calendar) => state.connections.some((one) => one.id === calendar?.connection && one.provider === MAKERS[call])
  const [saved, setSaved] = useState<Offer>(() => setup.offers.find((one) => one.id === item) ?? newOffer(setup, home ?? calendars[0]?.id ?? null))
  const [draft, setDraft] = useState(saved)
  const known = setup.offers.find((one) => one.id === saved.id)
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const unsaved = draft !== saved && !same(draft, saved)
  // Someone may change or delete it on another device.
  useEffect(() => {
    if (unsaved || busy) return
    if (!known && item !== "new") onItem(undefined, true)
    else if (known && !same(known, saved)) {
      setSaved(known)
      setDraft(known)
    }
  }, [known, unsaved, busy])
  useGuard(unsaved, () => confirm(w.discardTitle, w.discardText, w.discard), pathOf({ area: "bookings", team: setup.team?.team.id, tab: "offers", item }))
  const go = (section: OfferSection) => onGo({ tab: "offers", item, section })
  const link = known && `${siteOf(setup)}/b/${page.handle}/${known.slug}`

  async function save() {
    const offer = cleaned(draft)
    const problem = problemOf(offer, setup, (id) => calendars.some((one) => one.id === id), (call, id) => makes(call, calendars.find((one) => one.id === id)))
    if (problem) {
      go(problem.section)
      return setError(problem.text)
    }
    if (known && !same(known, saved) && !(await confirm(w.changedTitle, w.changedText, w.saveAnyway))) return
    setBusy(true)
    const failure = await run({ action: "saveOffer", offer, ...(known && { was: known }) })
    setBusy(false)
    if (failure) return setError(failure === "stale" ? w.slugTaken : failure === "plan" ? w.planLimit : failure === "refused" ? w.changedNow : failure === "invalid" && offer.travel ? w.travelWrong : w.failed)
    setError(undefined)
    setSaved(offer)
    // What was typed meanwhile stays.
    setDraft((now) => (now === draft ? offer : now))
    onMessage(w.saved)
    if (item !== offer.id) {
      onCreated(offer.id)
      onGo({ tab: "offers", item: offer.id, section }, true)
    }
  }
  async function remove() {
    if (!(await confirm(w.deleteOffer, w.deleteOfferText(draft.title)))) return
    if (await run({ action: "deleteOffer", id: draft.id })) return setError(w.failed)
    onItem(undefined, true)
  }
  const about: Record<OfferSection, string> = {
    setup: (draft.lengths.length > 1 ? draft.lengths : [draft.minutes]).map((n) => w.minutes(n)).join(", "),
    times: draft.who ? (draft.who.everyone ? w.team.everyone : setup.team!.people.filter(({ id }) => turnOf(draft.who!, id)).map(({ name }) => name).join(", ")) : (scheduleOf(draft, setup)?.name ?? ""),
    form: w.questionCount(draft.questions.length),
    after: draft.confirm ? w.onRequest : w.atOnce,
    limits: draft.perDay ? w.limitDay(draft.perDay) : w.noticeShort(draft.notice ? w.minutes(draft.notice) : w.none),
  }
  const Section = draft.who && section === "times" ? WhoSection : PAGES[section]
  const icon = (name: OfferSection): IconName => (draft.who && name === "times" ? "people" : ICONS[name])
  const nameOf = (name: OfferSection) => (draft.who && name === "times" ? w.team.who : w.sections[name])
  const shown = <Preview draft={draft} page={page} section={section} preview={part.preview} home={scheduleOf(draft, setup)?.home} />
  return (
    <>
      <nav aria-label={w.offerNav} className="flex w-59 shrink-0 flex-col gap-0.5 border-r border-line bg-side px-3.5 py-3 phone:w-auto phone:flex-row phone:gap-1 phone:overflow-x-auto phone:border-r-0 phone:border-b phone:px-2 phone:py-2 phone:[scrollbar-width:none]">
        <button type="button" onClick={() => onItem()} className="mb-2 flex h-8.5 items-center gap-1.5 rounded-[7px] px-1 text-left text-mute hover:bg-hover hover:text-ink phone:mb-0 phone:size-10 phone:shrink-0 phone:justify-center" aria-label={w.back}><Icon name="left" /><span className="phone:hidden">{w.tabs.offers}</span></button>
        {OFFER_SECTIONS.map((name) => (
          <button key={name} ref={section === name ? reveal : undefined} type="button" aria-label={nameOf(name)} aria-current={section === name ? "page" : undefined} onClick={() => go(name)} className="flex min-h-11 items-center gap-2.5 rounded-[7px] px-2 text-left hover:bg-hover aria-[current=page]:bg-hover phone:min-h-10 phone:shrink-0 phone:px-3">
            <Icon name={icon(name)} />
            <span className="min-w-0 flex-1"><span className={`block ${section === name ? "font-semibold" : ""}`}>{nameOf(name)}</span><span className="block truncate text-xs text-mute phone:hidden">{about[name]}</span></span>
          </button>
        ))}
      </nav>
      <main className="min-w-0 flex-1 overflow-y-auto phone:min-h-0">
        <header className="sticky top-0 z-10 border-b border-line bg-paper px-8 py-2.5 phone:px-4">
          <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
            <h2 className="min-w-0 flex-1 truncate text-[17px] font-semibold tracking-tight">{draft.title || w.newOffer}</h2>
            <div className="contents phone:order-1 phone:flex phone:w-full phone:items-center phone:gap-1.5">
              <Toggle label={w.activeName(draft.title || w.newOffer)} checked={draft.active} onChange={(active) => setDraft({ ...draft, active })} />
              <span className="hidden flex-1 phone:block" />
              {link && <button type="button" aria-label={w.copyLink} title={w.copyLink} onClick={() => void copyLink(link, onMessage)} className="icon-button ml-1.5"><Icon name="copy" /></button>}
              {link && <a href={link} target="_blank" rel="noopener noreferrer" aria-label={w.openOffer} title={w.openOffer} className="icon-button"><Icon name="link" /></a>}
              {known && <button type="button" aria-label={w.remove} title={w.remove} onClick={() => void remove()} className="icon-button"><Icon name="trash" /></button>}
              <Dialog>
                <DialogTrigger type="button" className="button bg-side wide:hidden">{w.preview}</DialogTrigger>
                <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
                <DialogContent className="popup fixed inset-0 z-40 m-auto flex h-fit max-h-[calc(100dvh-2rem)] w-240 max-w-[calc(100vw-2rem)] flex-col">
                  <div className="flex items-center border-b border-line py-2 pr-2 pl-5"><DialogTitle className="flex-1 text-[15px] font-semibold">{w.preview}</DialogTitle><DialogClose aria-label={w.closePreview} className="icon-button"><Icon name="close" /></DialogClose></div>
                  <div className="@container overflow-y-auto p-5 text-[14px]">{shown}</div>
                </DialogContent>
              </Dialog>
            </div>
            <button type="submit" form="offer" disabled={busy} className="button primary ml-1.5">{w.save}</button>
          </div>
          {error && <p role="alert" className="mt-1.5 text-danger">{error}</p>}
        </header>
        {/* Apart from the header, because the form in the preview must not end up inside of this one. */}
        <form
          id="offer"
          noValidate
          onSubmit={(event) => {
            event.preventDefault()
            if (!busy) void save()
          }}
        >
          <div className="max-w-170 px-8 py-5 phone:px-4">
            <h3 className="mb-3 text-[15px] font-semibold phone:sr-only">{nameOf(section)}</h3>
            <Section {...part} draft={draft} known={known !== undefined} calendars={calendars} makes={makes} set={(change) => setDraft((now) => ({ ...now, ...change }))} />
          </div>
        </form>
      </main>
      <aside aria-label={w.preview} className="hidden w-[clamp(27rem,100vw-62rem,64rem)] shrink-0 overflow-y-auto border-l border-line bg-side p-5 wide:block">
        <p className="mb-3 text-mute"><strong className="font-semibold text-ink">{w.preview}.</strong> {w.previewText}</p>
        <div className="@container rounded-2xl border border-line bg-paper p-5 text-[14px] @3xl:p-8">{shown}</div>
      </aside>
    </>
  )
}
