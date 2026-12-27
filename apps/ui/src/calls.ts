import type { Calendar, Connection } from "./api"

/** Video calls that the provider of a calendar makes for an event. */
export type Call = "meet" | "teams"
/** Whose calendars such a call comes with. */
export const MAKERS: Record<Call, string> = { meet: "googleCalendar", teams: "microsoft365" }
export const CALLS = Object.keys(MAKERS) as Call[]
/** Private accounts at Microsoft have no Teams, for example. */
export const makesCalls = (connections: Connection[], call: Call, calendar?: Calendar) =>
  calendar?.calls !== false && connections.some((one) => one.id === calendar?.connection && one.provider === MAKERS[call])
/** Those to offer before there is a calendar to ask. An account that was just connected counts, because its calendars are still to come. */
export const callsWith = (connections: Connection[], calendars: Calendar[]) =>
  CALLS.filter((call) => connections.some((one) => {
    const own = calendars.filter((calendar) => calendar.connection === one.id)
    return one.provider === MAKERS[call] && (!own.length || own.some((calendar) => calendar.calls !== false))
  }))
/** Where an event goes when nobody chose a calendar. Those of other people come last, even where the user may write. */
export const firstHome = (able: Calendar[]) =>
  able.find((one) => one.visible && !one.shared) ?? able.find((one) => !one.shared) ?? able.find((one) => one.visible) ?? able[0]
