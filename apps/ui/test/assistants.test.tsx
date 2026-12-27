import { cleanup, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { Connect } from "../src/parts/Assistants"
import { returned, website } from "../src/shell"
import type { Store } from "../src/store"
import { A, FakeApi, FakeDisk } from "./fake-api"

const ASKED = "/connect?client_id=x&state=a%20b"
const user = userEvent.setup()
let api: FakeApi
beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
  history.replaceState(null, "", "/")
  api = new FakeApi()
})
const button = (name: string | RegExp) => screen.findByRole("button", { name })
const leave = vi.fn()
function ask(props: { ready?: boolean; offline?: boolean } = {}) {
  leave.mockReset()
  const store = { describeAssistant: (request: Record<string, string>) => api.describeAssistant("ws", request), admitAssistant: (request: Record<string, string>, rights: never[]) => api.admitAssistant("ws", request, rights) } as unknown as Store
  render(<Connect store={store} ready offline={false} email="ada@example.com" onHome={() => {}} leave={leave} {...props} />)
}

test("the user sees who asks and decides what it may do", async () => {
  history.replaceState(null, "", ASKED)
  ask()
  const heading = await screen.findByRole("heading", { name: "Helper wants to work with your Trinday" })
  await waitFor(() => expect(document.activeElement).toBe(heading))
  expect(screen.getByText("ai.example")).toBeTruthy()
  expect(screen.getByText("Signed in as ada@example.com")).toBeTruthy()
  // Without seeing events the rest is of no use.
  expect(screen.getByRole("checkbox", { name: "See events" })).toHaveProperty("disabled", true)
  await user.click(screen.getByRole("checkbox", { name: "Set up Trinday" }))
  await user.click(await button("Allow"))
  await waitFor(() => expect(leave).toHaveBeenCalledWith("https://ai.example/back?code=1&state=a b"))
  expect(api.letIn[0].rights).toEqual(["read", "events"])
})

test("cancelling lets nobody in and tells the program", async () => {
  history.replaceState(null, "", ASKED)
  ask()
  await user.click(await button("Cancel"))
  expect(leave).toHaveBeenCalledWith("https://ai.example/back?error=access_denied")
  expect(api.letIn).toEqual([])
})

test("a request that makes no sense and a server that is away are told apart", async () => {
  history.replaceState(null, "", "/connect")
  ask()
  await screen.findByRole("heading", { name: "This request does not work" })
  cleanup()
  ask({ ready: false, offline: true })
  await screen.findByRole("heading", { name: "Trinday cannot be reached right now" })
  expect(screen.queryByRole("button", { name: "Allow" })).toBeNull()
})

test("the request is still there after signing in, and comes before anything else", async () => {
  history.replaceState(null, "", ASKED)
  void website(() => {}).account!.signIn()
  history.replaceState(null, "", "/")
  returned()
  expect(location.pathname + location.search).toBe(ASKED)
  render(<App api={api} disk={new FakeDisk()} retryMs={20} />)
  await screen.findByRole("heading", { name: "Helper wants to work with your Trinday" })
  expect(screen.queryByRole("button", { name: "Today" })).toBeNull()
})

test("a link by mail opens in another tab, which knows the request for a while and once", () => {
  history.replaceState(null, "", ASKED)
  void website(() => {}).account!.signIn()
  sessionStorage.clear()
  history.replaceState(null, "", "/")
  returned()
  expect(location.pathname + location.search).toBe(ASKED)
  history.replaceState(null, "", "/")
  returned()
  expect(location.pathname).toBe("/")
  localStorage.setItem("connecting", JSON.stringify({ to: ASKED, until: Date.now() - 1 }))
  returned()
  expect(location.pathname).toBe("/")
})

test("the settings show the address and who is in, and end it", async () => {
  api.letIn = [{ id: A, name: "Helper", host: "ai.example", rights: ["read", "setup"], createdAt: "2026-12-27T10:00:00Z", usedAt: null }]
  history.replaceState(null, "", "/settings/integrations/assistants")
  render(<App api={api} disk={new FakeDisk()} retryMs={20} />)
  await screen.findByText("https://app.example.com/mcp")
  expect(screen.getByText("See events, Set up Trinday")).toBeTruthy()
  await user.click(await button("Copy"))
  expect(await navigator.clipboard.readText()).toBe("https://app.example.com/mcp")
  await user.click(await button("Disconnect Helper"))
  await user.click(await button("Disconnect"))
  await screen.findByText("Helper is disconnected.")
  expect(api.letIn).toEqual([])
  expect(screen.queryByText("Connected AIs")).toBeNull()
})
