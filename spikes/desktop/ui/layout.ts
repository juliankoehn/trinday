import { DAY, type Ev } from "./snap"
import type { Events } from "./week-grid"

export type Piece = { key: string; ev: Ev; day: number; from: number; to: number; lane: number; lanes: number }
export type Bar = { ev: Ev; first: number; last: number; before: boolean; after: boolean; row: number }

function toPieces(ev: Ev): Piece[] {
  const piece = { ev, lane: 0, lanes: 1 }
  const pieces = [{ ...piece, key: ev.id, day: ev.day, from: ev.startMin, to: Math.min(DAY, ev.endMin) }]
  if (ev.endMin > DAY) pieces.push({ ...piece, key: `${ev.id}#1`, day: ev.day + 1, from: 0, to: ev.endMin - DAY })
  return pieces.filter(({ day }) => day >= 0 && day <= 6)
}

function assignLanes(pieces: Piece[]) {
  let group: Piece[] = []
  let end = -1
  const close = () => {
    const lanes = Math.max(0, ...group.map((piece) => piece.lane + 1))
    for (const piece of group) piece.lanes = lanes
    group = []
  }
  for (const piece of pieces.sort((a, b) => a.from - b.from || b.to - a.to)) {
    if (piece.from >= end) close()
    const taken = new Set(group.filter((other) => other.to > piece.from).map((other) => other.lane))
    while (taken.has(piece.lane)) piece.lane++
    group.push(piece)
    end = Math.max(end, piece.to)
  }
  close()
}

function toBar(ev: Ev): Bar {
  const last = ev.day + (ev.days ?? Math.ceil(ev.endMin / DAY)) - 1
  return { ev, first: Math.max(0, ev.day), last: Math.min(6, last), before: ev.day < 0, after: last > 6, row: 0 }
}

export function layoutWeek(events: Events): { pieces: Piece[]; bars: Bar[]; rows: number } {
  const all = Object.values(events)
  const inBar = (ev: Ev) => ev.days !== undefined || ev.endMin - ev.startMin >= DAY

  const pieces = all.filter((ev) => !inBar(ev)).flatMap(toPieces)
  for (let day = 0; day < 7; day++) assignLanes(pieces.filter((piece) => piece.day === day))

  const bars = all
    .filter(inBar)
    .map(toBar)
    .filter(({ first, last }) => first <= last)
    .sort((a, b) => a.first - b.first || b.last - a.last)
  const rowEnds: number[] = []
  for (const bar of bars) {
    const free = rowEnds.findIndex((end) => end < bar.first)
    bar.row = free === -1 ? rowEnds.length : free
    rowEnds[bar.row] = bar.last
  }
  return { pieces, bars, rows: rowEnds.length }
}
