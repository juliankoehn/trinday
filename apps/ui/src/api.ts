import type { CalendarEvent } from "./core"
import { tauri } from "./shell"

export type Calendar = {
  id: string; name: string; color: string; visible: boolean; version: number
  /** For new events in it; empty leaves it to the settings. The three are missing in calendars kept by an older version. */
  reminders?: number[] | null
  allDayReminders?: number[] | null
  /** Numbers from 1 to 9 it can be shown with. */
  sets?: number[]
}
export type Snapshot = { calendars: Calendar[]; events: CalendarEvent[] }
type Batch<T> = { upsert: T[]; delete: { id: string; version: number }[] }
export type ChangeRequest = { id: string; calendars: Batch<Calendar>; events: Batch<CalendarEvent> }

/** `unavailable` may work later; every other kind will fail again. */
export type Failure = "unavailable" | "unauthenticated" | "notFound" | "stale" | "invalid"
export class ApiError extends Error {
  constructor(readonly kind: Failure) {
    super(kind)
  }
}

export type Api = {
  session(): Promise<{ workspaceId: string }>
  snapshot(workspace: string): Promise<Snapshot>
  change(workspace: string, request: ChangeRequest): Promise<Snapshot>
}

type Reply = { status: number; body: string }

async function send(method: "GET" | "POST", path: string, body?: string): Promise<Reply> {
  if (tauri) return tauri.core.invoke("api", { method, path, body })
  const response = await fetch(path, { method, body, headers: { "content-type": "application/json" }, signal: AbortSignal.timeout(15_000) })
  return { status: response.status, body: await response.text() }
}

const FAILURES: Record<number, Failure> = { 401: "unauthenticated", 404: "notFound", 409: "stale", 413: "invalid", 422: "invalid" }

async function call<T>(method: "GET" | "POST", path: string, body?: object): Promise<T> {
  let reply: Reply
  try {
    reply = await send(method, path, body && JSON.stringify(body))
  } catch {
    throw new ApiError("unavailable")
  }
  if (reply.status === 200) return JSON.parse(reply.body)
  throw new ApiError(FAILURES[reply.status] ?? "unavailable")
}

export const api: Api = {
  session: () => call("GET", "/api/session"),
  snapshot: (workspace) => call("GET", `/api/workspaces/${workspace}/snapshot`),
  change: (workspace, request) => call("POST", `/api/workspaces/${workspace}/changes`, request),
}
