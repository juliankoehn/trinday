import { format, t } from "../i18n"

const { booking } = t
export const w = {
  ...booking,
  minutes: (n: number) => (n && n % 1440 === 0 ? booking.minutes(n / 1440, "day") : n && n % 60 === 0 ? booking.minutes(n / 60, "hour") : booking.minutes(n, "minute")),
}

/** A UTC time as a clock in `tz` shows it, like 2026-12-24T09:00. */
export const inTz = (utc: string, tz: string) => new Date(utc).toLocaleString("sv", { timeZone: tz }).slice(0, 16).replace(" ", "T")
export const longDay = (local: string) => format(local.slice(0, 10), { weekday: "long", day: "numeric", month: "long", year: "numeric" })
const HALF_A_YEAR = 182 * 86_400_000
/** The year only when it could be mistaken. */
export const shortDay = (local: string) => format(local.slice(0, 10), { weekday: "short", day: "numeric", month: "short", ...(Math.abs(Date.parse(local.slice(0, 10)) - Date.now()) > HALF_A_YEAR && { year: "numeric" }) })

export async function copyLink(url: string, onMessage: (text: string) => void) {
  onMessage(await navigator.clipboard.writeText(url).then(() => w.copied, () => w.notCopied))
}

/** On a phone the pages stand in a row that is wider than the screen. */
export const reveal = (tab: HTMLElement | null) => tab?.scrollIntoView?.({ block: "nearest", inline: "center" })
