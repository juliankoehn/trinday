import { useState } from "react"
import { Choice } from "../parts/Choice"
import { Icon } from "../parts/icons"
import type { Setup } from "./api"
import { siteOf } from "./Bookings"
import { Field } from "./Offers"
import { copyLink, w } from "./words"

const inQuotes = (text: string) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;")
/** What people put into their website. */
export const codeOf = (site: string, page: string, button?: string) =>
  `<script type="module" src="${site}/embed.js"></script>\n<trinday-booking page="${inQuotes(page)}"${button ? ` button="${inQuotes(button)}"` : ""}></trinday-booking>`

/** Makes the lines that bring the booking page into a website. */
export function Embed({ setup, onMessage }: { setup: Setup; onMessage: (text: string) => void }) {
  const [slug, setSlug] = useState("")
  const [form, setForm] = useState<"page" | "button">("page")
  const [button, setButton] = useState(w.embed.buttonSample)
  const { handle } = setup.page!
  const code = codeOf(siteOf(setup), slug ? `${handle}/${slug}` : handle, form === "button" ? button.trim() || w.embed.buttonSample : undefined)
  return (
    <div className="max-w-160">
      <p className="mb-4 leading-relaxed text-mute">{w.embed.text}</p>
      <Field label={w.embed.what}><div className="max-w-90"><Choice label={w.embed.what} value={slug || "*"} items={[{ value: "*", label: w.embed.all }, ...setup.offers.map((offer) => ({ value: offer.slug, label: offer.title }))]} onChange={(next) => setSlug(next === "*" ? "" : next)} /></div></Field>
      <Field label={w.embed.how}><div className="max-w-90"><Choice label={w.embed.how} value={form} items={[{ value: "page", label: w.embed.inPage }, { value: "button", label: w.embed.asButton }]} onChange={(next) => setForm(next as typeof form)} /></div></Field>
      {form === "button" && <Field label={w.embed.button}><input value={button} maxLength={60} onChange={(event) => setButton(event.target.value)} className="field max-w-90" /></Field>}
      <div className="mt-6 rounded-xl bg-side p-3 pl-4">
        <div className="mb-1 flex items-center"><h3 className="flex-1 font-semibold">{w.embed.code}</h3><button type="button" onClick={() => void copyLink(code, onMessage)} className="button primary"><Icon name="copy" />{w.embed.copy}</button></div>
        <pre className="font-mono text-xs leading-relaxed whitespace-pre-wrap wrap-anywhere select-text"><code>{code}</code></pre>
      </div>
      <p className="mt-3 leading-relaxed text-mute">{w.embed.hint}</p>
    </div>
  )
}
