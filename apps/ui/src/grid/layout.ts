import { barDays, DAY, isBar, type Item } from "./item"

export type Piece = { key: string; item: Item; day: number; from: number; to: number; lane: number; lanes: number }
export type Bar = { item: Item; first: number; last: number; before: boolean; after: boolean; row: number }

function toPieces(item: Item, columns: number): Piece[] {
  const piece = { item, lane: 0, lanes: 1 }
  const pieces = [{ ...piece, key: item.id, day: item.day, from: item.startMin, to: Math.min(DAY, item.endMin) }]
  if (item.endMin > DAY) pieces.push({ ...piece, key: `${item.id}#1`, day: item.day + 1, from: 0, to: item.endMin - DAY })
  return pieces.filter(({ day }) => day >= 0 && day < columns)
}

/** Shorter events are drawn this tall, so they must not overlap below that. */
export const MIN_HEIGHT = 22

function assignLanes(pieces: Piece[]) {
  let group: Piece[] = []
  let end = -1
  const bottom = (piece: Piece) => Math.max(piece.to, piece.from + MIN_HEIGHT)
  const close = () => {
    const lanes = Math.max(0, ...group.map((piece) => piece.lane + 1))
    for (const piece of group) piece.lanes = lanes
    group = []
  }
  for (const piece of pieces.sort((a, b) => a.from - b.from || b.to - a.to)) {
    if (piece.from >= end) close()
    const taken = new Set(group.filter((other) => bottom(other) > piece.from).map((other) => other.lane))
    while (taken.has(piece.lane)) piece.lane++
    group.push(piece)
    end = Math.max(end, bottom(piece))
  }
  close()
}

/** The part of an item between two days, for the bar above the grid and for a week of the month. */
function toBar(item: Item, from: number, columns: number): Bar | undefined {
  const start = item.day - from
  const last = start + (isBar(item) ? barDays(item) : 1) - 1
  if (last < 0 || start >= columns) return
  return { item, first: Math.max(0, start), last: Math.min(columns - 1, last), before: start < 0, after: last >= columns, row: 0 }
}

function assignRows(bars: Bar[]) {
  const rows: Bar[][] = []
  for (const bar of bars) {
    const free = rows.findIndex((row) => row.every((other) => other.last < bar.first || other.first > bar.last))
    bar.row = free === -1 ? rows.length : free
    ;(rows[bar.row] ??= []).push(bar)
  }
  return rows.length
}

const order = (a: Bar, b: Bar) =>
  Number(isBar(b.item)) - Number(isBar(a.item)) || a.first - b.first || b.last - a.last || a.item.startMin - b.item.startMin

export function layoutDays(items: Item[], columns: number) {
  const pieces = items.filter((item) => !isBar(item)).flatMap((item) => toPieces(item, columns))
  for (let day = 0; day < columns; day++) assignLanes(pieces.filter((piece) => piece.day === day))
  const bars = items.filter(isBar).flatMap((item) => toBar(item, 0, columns) ?? []).sort(order)
  return { pieces, bars, rows: assignRows(bars) }
}

export function layoutMonth(items: Item[], weeks: number) {
  return Array.from({ length: weeks }, (_, week) => {
    const bars = items.flatMap((item) => toBar(item, week * 7, 7) ?? []).sort(order)
    assignRows(bars)
    return bars
  })
}

/** Keeps what fits into `rows` and counts the rest for each day. The last row makes room for that count. */
export function limitRows(bars: Bar[], rows: number, columns: number) {
  const covers = (bar: Bar, day: number) => bar.first <= day && bar.last >= day
  const full = Array.from({ length: columns }, (_, day) => bars.some((bar) => covers(bar, day) && bar.row >= rows))
  const fits = (bar: Bar) => bar.row < rows - 1 || (bar.row === rows - 1 && !full.slice(bar.first, bar.last + 1).includes(true))
  const shown = bars.filter(fits)
  const hidden = full.map((_, day) => bars.filter((bar) => covers(bar, day) && !fits(bar)).length)
  return { shown, hidden }
}
