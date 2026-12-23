/** The repeat choices of the editor. Everything else stays untouched as a custom rule. */
export const RULES = {
  none: null,
  daily: "FREQ=DAILY",
  weekdays: "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
  weekly: "FREQ=WEEKLY",
  biweekly: "FREQ=WEEKLY;INTERVAL=2",
  monthly: "FREQ=MONTHLY",
  yearly: "FREQ=YEARLY",
}
export type RuleName = keyof typeof RULES | "custom"

const withoutUntil = (rule: string) => rule.split(";").filter((part) => !part.startsWith("UNTIL=")).join(";")

export function nameOf(rule: string | null): RuleName {
  if (!rule) return "none"
  const plain = withoutUntil(rule)
  return (Object.keys(RULES) as (keyof typeof RULES)[]).find((name) => RULES[name] === plain) ?? "custom"
}

/** The last day of the rule, or null when it has no end date. */
export function untilOf(rule: string | null) {
  const [, year, month, day, time] = rule?.match(/UNTIL=(\d{4})(\d\d)(\d\d)(?:T(\d{6}))?/) ?? []
  if (!year) return null
  if (!time) return `${year}-${month}-${day}`
  const date = new Date(`${year}-${month}-${day}T${time.slice(0, 2)}:${time.slice(2, 4)}Z`)
  return new Intl.DateTimeFormat("sv").format(date)
}

export function withUntil(rule: string, until: string | null) {
  return until ? `${withoutUntil(rule)};UNTIL=${until.replaceAll("-", "")}` : withoutUntil(rule)
}
