import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTrigger } from "@ui-sdk/react/dialog"
import { useEffect, useState } from "react"
import { createRoot } from "react-dom/client"
import { publicApi } from "../book/api"
import { Book } from "../book/Book"
import { styleOf } from "../book/Card"
import { insideWay, WayProvider } from "../book/way"
import { locale, t } from "../i18n"
import { Icon } from "../parts/icons"
import { dress } from "./styles"

type Props = { site: string; page: string; button?: string }

function Inside({ site, page }: Props) {
  const [way] = useState(() => insideWay(site, page))
  const [api] = useState(() => publicApi(site))
  return <WayProvider value={way}><Book api={api} /></WayProvider>
}

const LONGEST_WAIT = 500
/** A button that opens the booking page over the website. */
export function Opener({ button, ...props }: Props) {
  // It waits a moment for its colour instead of changing it in front of everyone.
  const [color, setColor] = useState<string | null>()
  useEffect(() => {
    publicApi(props.site).page(props.page.split("/")[0]).then(({ brand }) => setColor(brand?.color ?? null), () => setColor(null))
    const timer = setTimeout(() => setColor((color) => color ?? null), LONGEST_WAIT)
    return () => clearTimeout(timer)
  }, [])
  return (
    <Dialog>
      <DialogTrigger {...styleOf(color)} className={`button primary h-10 px-5 text-[14px] ${color === undefined ? "opacity-0" : ""}`}>{button}</DialogTrigger>
      <DialogBackdrop className="fixed inset-0 size-full bg-scrim" />
      <DialogContent aria-label={button} className="fixed inset-0 m-auto flex h-[min(49rem,calc(100dvh-2rem))] w-250 max-w-[calc(100vw-2rem)] flex-col overflow-y-auto rounded-3xl bg-side px-3 pb-5 text-ink shadow-pop sm:px-5">
        <div className="flex h-12 shrink-0 items-center justify-end"><DialogClose aria-label={t.close} className="icon-button size-9"><Icon name="close" /></DialogClose></div>
        <Inside {...props} />
      </DialogContent>
    </Dialog>
  )
}

/** Gives back what takes it away again. */
export function mount(root: ShadowRoot, site: string, page: string, button?: string) {
  dress(root)
  const place = document.createElement("div")
  Object.assign(place, { lang: locale, className: "inside text-left font-sans text-[14px] text-ink tabular-nums antialiased" })
  place.dataset.theme = "light"
  root.replaceChildren(place)
  const app = createRoot(place)
  app.render(button ? <Opener site={site} page={page} button={button} /> : <Inside site={site} page={page} />)
  return () => {
    app.unmount()
    place.remove()
  }
}
