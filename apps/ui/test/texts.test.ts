import { parse } from "@formatjs/icu-messageformat-parser"
import { describe, expect, it } from "vitest"
import de from "../src/locales/de.json"
import en from "../src/locales/en.json"
import { choose, filled, textsOf } from "../src/texts"

const all = import.meta.glob<Record<string, unknown>>("../src/locales/*.json", { eager: true, import: "default" })
const flat = (value: unknown, path = ""): [string, string][] =>
  typeof value === "string" ? [[path, value]] : Object.entries(value as object).flatMap(([key, inner]) => flat(inner, path ? `${path}.${key}` : key))
type Part = { type: number; value?: string; options?: Record<string, { value: Part[] }> }
const names = (parts: Part[]): string[] => [...new Set(parts.flatMap(({ type, value, options }) => [...(type ? [value!] : []), ...Object.values(options ?? {}).flatMap((one) => names(one.value))]))].filter((name) => name !== undefined).sort()
const namesIn = (text: string) => names(parse(text, { ignoreTag: true }) as Part[])

describe("languages", () => {
  const model = new Map(flat(en))
  it.each(Object.keys(all))("%s fits the code", (file) => {
    for (const [key, text] of flat(all[file])) {
      // Lists may have another length.
      if (/\.\d+$/.test(key) && !model.has(key)) continue
      expect(model.has(key), `${key} is unknown`).toBe(true)
      expect(namesIn(text), key).toEqual(namesIn(model.get(key)!))
    }
  })
  it("has everything in German", () => expect(flat(de).map(([key]) => key)).toEqual(flat(en).map(([key]) => key)))
  it("counts as the language does", () => {
    const [german, polish] = [textsOf(de, "de"), textsOf({ ...en, days: "{n, plural, one{{n} dzień} few{{n} dni} many{{n} dni!} other{?}}" }, "pl")]
    expect([german.days(1), german.days(3), german.every(1, "WEEKLY"), german.every(2, "WEEKLY")]).toEqual(["1 Tag", "3 Tage", "Wöchentlich", "Alle 2 Wochen"])
    expect([polish.days(1), polish.days(2), polish.days(5)]).toEqual(["1 dzień", "2 dni", "5 dni!"])
    expect(german.deleteText("{n} <b>'x'")).toBe("„{n} <b>'x'“ wird gelöscht.")
  })
  it("fills gaps from English", () => {
    expect(filled({ today: "Oggi", booking: { save: "Salva" } }, en)).toMatchObject({ today: "Oggi", next: en.next, booking: { save: "Salva", back: en.booking.back } })
  })
  it("takes the first language it has", () => {
    expect(choose(["fr-CA", "de-AT", "en"], ["de", "en"])).toEqual({ lang: "de", locale: "de-AT" })
    expect(choose(["pt-BR"], ["en", "pt", "pt-BR"])).toEqual({ lang: "pt-BR", locale: "pt-BR" })
    expect(choose(["ja"], ["de", "en"])).toEqual({ lang: "en", locale: "ja" })
  })
})
