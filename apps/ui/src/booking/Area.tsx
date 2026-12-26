import { type ComponentProps, lazy, Suspense } from "react"
import type { Bookings } from "./Bookings"
import type { FirstPage as Page } from "./FirstPage"
import type { JoinTeam as Join } from "./JoinTeam"
import { w } from "./words"

const load = () => import("./Bookings").then(({ Bookings }) => ({ default: Bookings }))
/** A page that is open for long asks for files the server no longer has. */
const Missing = () => (
  <main className="flex flex-1 flex-col items-center justify-center gap-3">
    <p role="alert">{w.unreachable}</p>
    <button type="button" className="button bg-side" onClick={() => location.reload()}>{w.retry}</button>
  </main>
)
const Loaded = lazy(() => load().catch(() => ({ default: Missing as typeof Bookings })))

/** Gets the area while nothing else is going on, so that it opens at once and also without a connection. */
export const prepareBookings = () => void setTimeout(() => load().catch(() => undefined), 3000)

export const BookingArea = (props: ComponentProps<typeof Bookings>) => <Suspense><Loaded {...props} /></Suspense>

const First = lazy(() => import("./FirstPage").then(({ FirstPage }) => ({ default: FirstPage }), () => ({ default: Missing as unknown as typeof Page })))
export const FirstPage = (props: ComponentProps<typeof Page>) => <Suspense fallback={<p aria-busy className="h-60" />}><First {...props} /></Suspense>

const Invited = lazy(() => import("./JoinTeam").then(({ JoinTeam }) => ({ default: JoinTeam }), () => ({ default: (() => null) as unknown as typeof Join })))
export const JoinTeam = (props: ComponentProps<typeof Join>) => <Suspense><Invited {...props} /></Suspense>
