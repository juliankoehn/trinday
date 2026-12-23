import { expect, test } from "vitest"
import { snapMove, snapResize } from "./snap"

const ev = { id: "a", day: 2, startMin: 600, endMin: 660, hue: "work", title: "A" } as const

test("snaps to 15 minutes", () => expect(snapMove(ev, 1, 22)).toMatchObject({ day: 3, startMin: 615, endMin: 675 }))
test("keeps length at midnight", () => expect(snapMove(ev, 0, 2000)).toMatchObject({ startMin: 1380, endMin: 1440 }))
test("stays inside the week", () => expect(snapMove(ev, -9, 0).day).toBe(0))
test("never shorter than 15 minutes", () => expect(snapResize(ev, -500).endMin).toBe(615))
