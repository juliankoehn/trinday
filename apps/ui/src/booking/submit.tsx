import { useState } from "react"
import { ApiError, type Failure } from "../api"
import { w } from "./words"

export const kindOf = (error: unknown): Failure => (error instanceof ApiError ? error.kind : "unavailable")
export const problemOf = (failure: Failure) => (failure === "invalid" ? w.team.nameWrong : failure === "plan" ? w.planLimit : failure === "tooMany" ? w.tooMany : w.failed)
export const popup = "popup fixed inset-0 z-40 m-auto h-fit w-105 max-w-[calc(100vw-2rem)] p-5"

/** Submits once at a time and says what went wrong. */
export function useSubmit() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const submit = (work: () => Promise<string | undefined>) => (event: React.FormEvent) => {
    event.preventDefault()
    if (busy) return
    setBusy(true)
    void work().then(setError).finally(() => setBusy(false))
  }
  return { busy, error, submit }
}
export const Alert = ({ text }: { text?: string }) => text && <p role="alert" className="mt-3 text-danger">{text}</p>
