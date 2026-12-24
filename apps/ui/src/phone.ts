import { useSyncExternalStore } from "react"

/** The same as the `phone` variant in app.css. A phone on its side is wide but low. */
export const PHONE = "(max-width: 767px), (max-height: 500px) and (pointer: coarse)"

const subscribe = (listener: () => void) => {
  const query = matchMedia(PHONE)
  query.addEventListener("change", listener)
  return () => query.removeEventListener("change", listener)
}
export const usePhone = () => useSyncExternalStore(subscribe, () => matchMedia(PHONE).matches)
