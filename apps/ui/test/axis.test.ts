import { expect, test } from "vitest"
import { axisTime } from "../src/i18n"

test("the hours beside the grid are short enough for one line", () => {
  expect(axisTime("2026-12-23T10:00").replace(/\s/g, " ")).toBe("10 AM")
  expect(axisTime("2026-12-23T09:30").replace(/\s/g, " ")).toBe("9:30 AM")
  expect(axisTime("2026-12-23T22:42", true)).toBe("10:42")
})
