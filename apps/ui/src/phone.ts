import { useSyncExternalStore } from "react"

/** The same as the `phone` variant in app.css. A phone on its side is wide but low. */
export const PHONE = "(max-width: 767px), (max-height: 500px) and (pointer: coarse)"

const subscribe = (listener: () => void) => {
  const query = matchMedia(PHONE)
  query.addEventListener("change", listener)
  return () => query.removeEventListener("change", listener)
}
/**
 * Safari on an iPhone or iPad zooms into small fields, stays there, and even keeps that after a reload, so half of the app is out of sight.
 * It takes this limit for its own zoom only: people can still zoom with two fingers. Other browsers would stop them, so they do not get it.
 */
export function keepScale() {
  const apple = navigator.maxTouchPoints > 1 && /AppleWebKit/.test(navigator.userAgent) && !/Android|Chrome\//.test(navigator.userAgent)
  const viewport = document.querySelector<HTMLMetaElement>('meta[name="viewport"]')
  if (apple && viewport && !viewport.content.includes("maximum-scale")) viewport.content += ", maximum-scale=1"
}

export const usePhone = () => useSyncExternalStore(subscribe, () => matchMedia(PHONE).matches)
