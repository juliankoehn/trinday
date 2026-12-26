import type { CSSProperties, ReactNode } from "react"
import { t } from "../i18n"
import { useWay } from "./way"

/** What someone made of their booking page. The pictures are addresses to show. */
export type Brand = { color: string | null; /** Without the note that the page is made with Trinday. */ plain: boolean; logo: string | null; cover: string | null }

const channel = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4)
/** How far a colour stands out from white, from 1 to 21. */
export function contrastToWhite(color: string) {
  const [red, green, blue] = [1, 3, 5].map((at) => channel(parseInt(color.slice(at, at + 2), 16) / 255))
  return 1.05 / (0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05)
}
/** Whatever the colour is, one of the two can be read on it. */
export const inkOn = (color: string) => (contrastToWhite(color) >= 4.5 ? "#ffffff" : "#000000")

/** For whatever shows the colour. */
export const styleOf = (color?: string | null) => ({
  style: color ? ({ "--color-brand": color, "--color-on-brand": inkOn(color) } as CSSProperties) : undefined,
  "data-pale": (color && contrastToWhite(color) < 3) || undefined,
})

/** The card that a booking page consists of, with its look. */
export function Card({ brand, wide, children }: { brand?: Brand; wide?: boolean; children: ReactNode }) {
  const { site, inside } = useWay()
  // A website has a main part of its own.
  const Part = inside ? "div" : "main"
  return (
    <>
      <Part {...styleOf(brand?.color)} className={`@container mx-auto w-full shrink-0 grow rounded-2xl border border-line bg-paper p-6 sm:p-8 ${wide ? "max-w-240" : "max-w-130"}`}>
        {brand?.cover && <img src={brand.cover} alt="" className="-mx-6 -mt-6 mb-6 h-32 w-[calc(100%+3rem)] max-w-none rounded-t-[15px] object-cover sm:-mx-8 sm:-mt-8 sm:h-44 sm:w-[calc(100%+4rem)]" />}
        {brand?.logo && <img src={brand.logo} alt="" className="mb-5 h-auto max-h-14 w-auto max-w-52" />}
        {children}
      </Part>
      {!brand?.plain && <footer className="pt-5 text-center text-mute"><a href={`${site}/`} target={inside ? "_blank" : undefined} className="rounded-sm hover:text-ink">{t.app}</a></footer>}
    </>
  )
}
