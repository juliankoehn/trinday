import { expect, test } from "vitest"
import { addMonths, daysBetween, rangeOf, startOfWeek, timeAt } from "../src/dates"

test("days and weeks", () => {
  expect(startOfWeek("2026-12-27", 1)).toBe("2026-12-21")
  expect(startOfWeek("2026-12-27", 7)).toBe("2026-12-27")
  expect(daysBetween("2026-03-28", "2026-03-30")).toBe(2)
  expect(timeAt("2026-12-31", 1500)).toBe("2027-01-01T01:00")
})
test("months keep the day where they can", () => {
  expect(addMonths("2026-01-31", 1)).toBe("2026-02-28")
  expect(addMonths("2026-01-15", -1)).toBe("2025-12-15")
})
test("a month shows whole weeks", () => {
  expect(rangeOf("month", "2026-12-23", { firstDay: 1 })).toEqual({ from: "2026-11-30", days: 35, columns: 7 })
  expect(rangeOf("month", "2027-02-10", { firstDay: 1 })).toEqual({ from: "2027-02-01", days: 28, columns: 7 })
})

test("without weekends a week has five days and starts on Monday, whatever the region", () => {
  const options = { firstDay: 7, weekends: false }
  expect(rangeOf("week", "2026-12-23", options)).toEqual({ from: "2026-12-21", days: 5, columns: 5 })
  // August 2026 starts on a Saturday, so its first box is Monday the 3rd.
  expect(rangeOf("month", "2026-08-15", options)).toEqual({ from: "2026-08-03", days: 35, columns: 5 })
  expect(rangeOf("two", "2026-12-23", options)).toEqual({ from: "2026-12-21", days: 14, columns: 5 })
})
test("a number of days starts at the chosen one", () => {
  expect(rangeOf("days", "2026-12-23", { firstDay: 1, count: 4 })).toEqual({ from: "2026-12-23", days: 4, columns: 4 })
})
