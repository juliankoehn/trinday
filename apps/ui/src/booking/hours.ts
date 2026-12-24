import type { Hours } from "./api"

/** In order, and what touches or overlaps in one piece. Nothing when a time ends before it starts. */
export function tidy(hours: Hours[]): Hours[] | undefined {
  if (hours.some(([from, until]) => from >= until)) return
  const all: Hours[] = []
  for (const [from, until] of [...hours].sort((a, b) => a[0] - b[0])) {
    const last = all.at(-1)
    if (last && from <= last[1]) last[1] = Math.max(last[1], until)
    else all.push([from, until])
  }
  return all
}

/** An hour after the last one, or what is left of the day. */
export function another(hours: Hours[]): Hours | undefined {
  if (!hours.length) return [9 * 60, 17 * 60]
  const from = Math.max(...hours.map(([, until]) => until)) + 60
  return from < 1440 ? [from, Math.min(from + 60, 1440)] : undefined
}

/** Something that can be part of an address. */
export const slugOf = (text: string) =>
  text.toLowerCase().replaceAll("ä", "ae").replaceAll("ö", "oe").replaceAll("ü", "ue").replaceAll("ß", "ss")
    .normalize("NFKD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").slice(0, 40).replace(/^-+|-+$/g, "")
export const isSlug = (text: string) => text.length <= 60 && /^[a-z0-9]+(-[a-z0-9]+)*$/.test(text)
