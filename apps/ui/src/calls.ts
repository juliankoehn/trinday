import type { Calendar } from "./api"

/** Video calls that the provider of a calendar makes for an event. */
export type Call = "meet" | "teams"
/** Whose calendars such a call comes with. */
export const MAKERS: Record<Call, string> = { meet: "googleCalendar", teams: "microsoft365" }
export const CALLS = Object.keys(MAKERS) as Call[]
/** Where an event goes when nobody chose a calendar. Those of other people come last, even where the user may write. */
export const firstHome = (able: Calendar[]) =>
  able.find((one) => one.visible && !one.shared) ?? able.find((one) => !one.shared) ?? able.find((one) => one.visible) ?? able[0]
