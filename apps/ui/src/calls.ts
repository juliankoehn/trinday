/** Video calls that the provider of a calendar makes for an event. */
export type Call = "meet" | "teams"
/** Whose calendars such a call comes with. */
export const MAKERS: Record<Call, string> = { meet: "googleCalendar", teams: "microsoft365" }
export const CALLS = Object.keys(MAKERS) as Call[]
