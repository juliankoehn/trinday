import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox"
import { useState } from "react"
import { viewTz } from "../dates"
import { Swatch } from "../parts/Choice"
import { Icon } from "../parts/icons"
import { locale } from "../i18n"
import { Row } from "../parts/Preferences"
import { Toggle } from "../parts/Toggle"
import { useGuard } from "../route"
import { tauri } from "../shell"
import type { Page } from "./api"
import { AddressInput, type Part, siteOf } from "./Bookings"
import { isSlug } from "./hours"
import { Field } from "./Offers"
import { copyLink, w } from "./words"

export function PageForm({ setup, state, run, onMessage, confirm, page }: Part & { page: Page }) {
  const [edit, setEdit] = useState(page)
  const [initial, setInitial] = useState(page)
  useGuard(edit !== initial && JSON.stringify(edit) !== JSON.stringify(initial), () => confirm(w.discardTitle, w.discardText, w.discard))
  const [error, setError] = useState<string>()
  const [busy, setBusy] = useState(false)
  const link = `${siteOf(setup)}/b/${page.handle}`
  async function save() {
    if (!edit.name.trim()) return setError(w.nameMissing)
    if (!isSlug(edit.handle) || edit.handle.length < 3) return setError(w.handleWrong)
    setBusy(true)
    // Calendars that are gone would only pile up.
    const failure = await run({ action: "savePage", page: { ...edit, lang: locale, name: edit.name.trim(), ignored: edit.ignored.filter((id) => state.calendars.has(id)) }, tz: viewTz(), hours: w.workHours })
    setBusy(false)
    setError(failure && (failure === "stale" ? w.handleTaken : w.failed))
    if (failure) return
    setInitial(edit)
    onMessage(w.saved)
  }
  return (
    <form
      noValidate className="gap-x-14 @5xl:grid @5xl:grid-cols-2"
      onSubmit={(event) => {
        event.preventDefault()
        void save()
      }}
    >
      <div className="col-span-2 mb-6 flex items-center gap-1.5 rounded-[10px] bg-side p-2 pl-3 phone:flex-wrap">
        <span className="min-w-0 flex-1 truncate font-medium select-text phone:basis-full phone:py-1.5">{link.replace(/^https?:\/\//, "")}</span>
        <button type="button" onClick={() => void copyLink(link, onMessage)} className="button phone:-ml-2"><Icon name="copy" />{w.copyLink}</button>
        {!tauri && <a href={link} target="_blank" rel="noopener" className="button">{w.openPage}</a>}
      </div>
      <div className="max-w-150">
      <Field label={w.pageName} text={w.pageNameText}><input value={edit.name} maxLength={100} onChange={(event) => setEdit({ ...edit, name: event.target.value })} className="field max-w-90" /></Field>
      <Field label={w.handle} text={edit.handle === page.handle ? w.handleText : w.handleChanged}><AddressInput label={w.handle} prefix={`${siteOf(setup)}/b/`} value={edit.handle} onChange={(handle) => setEdit({ ...edit, handle })} /></Field>
      </div>
      <div className="max-w-150">
      <fieldset className="mt-6 @5xl:mt-0">
        <legend className="font-semibold">{w.busyCalendars}</legend>
        <p className="mb-1.5 text-mute">{w.busyText}</p>
        {[...state.calendars.values()].map((one) => {
          const counts = !edit.ignored.includes(one.id)
          return (
            <label key={one.id} className="-mx-1.5 flex min-h-8 cursor-pointer items-center gap-2.5 rounded-[7px] px-1.5 hover:bg-hover">
              <Checkbox aria-label={one.name} checked={counts} onCheckedChange={() => setEdit({ ...edit, ignored: counts ? [...edit.ignored, one.id] : edit.ignored.filter((id) => id !== one.id) })} className="grid size-4.5 shrink-0 cursor-pointer place-items-center rounded-[5px] border-[1.6px] border-edge data-checked:border-ink data-checked:bg-ink data-checked:text-paper">
                <CheckboxIndicator><Icon name="check" /></CheckboxIndicator>
              </Checkbox>
              <Swatch color={one.color} /><span className="truncate">{one.name}</span>
            </label>
          )
        })}
      </fieldset>
      {setup.mail && <div className="mt-6"><Row title={w.notify} text={setup.email ? w.notifyText(setup.email) : w.notifyUnknown}><Toggle label={w.notify} checked={edit.notify} onChange={(notify) => setEdit({ ...edit, notify })} /></Row></div>}
      </div>
      <div className="col-span-2">
      {error && <p role="alert" className="mt-3 text-danger">{error}</p>}
      <button type="submit" disabled={busy} className="button primary mt-5">{w.save}</button>
      </div>
    </form>
  )
}
