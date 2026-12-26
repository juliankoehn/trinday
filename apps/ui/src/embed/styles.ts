import css from "../app.css?inline"

/** One rem is as large as the website likes, and ours are made for 16 pixels. Names of classes are followed by a backslash or an underscore there. */
export const inPixels = (css: string) => css.replace(/(\d*\.?\d+)rem(?![\w\\])/g, (_, n) => `${Number(n) * 16}px`)

/** Rules of the website win on the element itself, so what is usually inherited is cut off once more inside. The layer lets our own classes come after it. */
const HOST = `
:host { all: initial; display: block; }
:host([button]) { display: inline-block; }
@layer base { .inside { all: initial; display: block; line-height: 1.5; } }`

let sheets: CSSStyleSheet[] | undefined
/** Fonts and the kinds of variables only count for a whole document, and all the rest only in here. */
export function dress(root: ShadowRoot) {
  if (!sheets) {
    const [ours, whole, host] = [new CSSStyleSheet(), new CSSStyleSheet(), new CSSStyleSheet()]
    ours.replaceSync(inPixels(css))
    host.replaceSync(HOST)
    const shared = [...ours.cssRules].filter((rule) => rule instanceof CSSFontFaceRule || rule instanceof CSSPropertyRule)
    whole.replaceSync(shared.map(({ cssText }) => cssText).join("\n"))
    document.adoptedStyleSheets.push(whole)
    sheets = [ours, host]
  }
  root.adoptedStyleSheets = sheets
}
