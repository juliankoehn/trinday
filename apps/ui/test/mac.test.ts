import { expect, test } from "vitest"
import de from "../src/locales/de.json"
import en from "../src/locales/en.json"
import { isCopy } from "../src/grid/press"
import { forMac } from "../src/texts"

test.each([["de", de], ["en", en]])("a Mac shows its own keys in %s", (_, texts) => {
  const mac = JSON.stringify(forMac(texts))
  expect(forMac(texts)).toMatchObject({ controlKey: "⌘", deleteKey: "⌫" })
  expect(mac).toContain('"⌘ K"')
  expect(mac).toContain('"⌥ + ')
  expect(mac).not.toMatch(/\b(Strg|Ctrl|Entf|Del|Alt \+)(?![a-z])/)
})

test("other words stay as they are", () => {
  expect(forMac({ controlKey: "Strg", deleteKey: "Entf", text: "Entfernt alte Termine" }).text).toBe("Entfernt alte Termine")
})

test("dragging with ⌘ copies", () => {
  expect(isCopy(new MouseEvent("pointerup", { metaKey: true }))).toBe(true)
})
