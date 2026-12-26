import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { type Shell, type Updates, returned, website } from "../src/shell"
import { FakeApi, FakeDisk } from "./fake-api"

const user = userEvent.setup()
let updates: { fetch: ReturnType<typeof vi.fn<Updates["fetch"]>>; install: ReturnType<typeof vi.fn<Updates["install"]>> }

beforeEach(() => {
  localStorage.clear()
  localStorage.setItem("welcome", "done")
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  updates = { fetch: vi.fn(async () => ({ current: "0.1.0", ready: "0.2.0" })), install: vi.fn(async () => {}) }
})
afterEach(() => void vi.unstubAllGlobals())
const show = (shell: Shell = { plan: vi.fn(), background: vi.fn(), quit: vi.fn(), onShow: () => () => {}, updates }, api = new FakeApi(), notice?: string) =>
  render(<App api={api} disk={new FakeDisk()} retryMs={20} shell={shell} notice={notice} />)

test("a new version is offered and installed on a click only", async () => {
  show()
  await screen.findByRole("region", { name: "Trinday 0.2.0 is ready" })
  expect(updates.install).not.toHaveBeenCalled()
  await user.click(screen.getByRole("button", { name: "Install" }))
  expect(updates.install).toHaveBeenCalledOnce()
})

test("a version put off stays away until the next one", async () => {
  show()
  await screen.findByRole("region", { name: "Trinday 0.2.0 is ready" })
  await user.click(screen.getByRole("button", { name: "Later" }))
  expect(screen.queryByRole("region", { name: /is ready/ })).toBeNull()
})

test("closing the password window is no failure, anything else is", async () => {
  updates.install.mockRejectedValueOnce("cancelled").mockRejectedValueOnce("failed")
  show()
  await screen.findByRole("region", { name: "Trinday 0.2.0 is ready" })
  await user.click(screen.getByRole("button", { name: "Install" }))
  expect(screen.queryByText("The update could not be installed.")).toBeNull()
  await user.click(screen.getByRole("button", { name: "Install" }))
  await screen.findByText("The update could not be installed.")
})

test("the settings show the version and look for a new one", async () => {
  updates.fetch.mockResolvedValue({ current: "0.1.0", ready: null })
  show()
  await waitFor(() => expect(updates.fetch).toHaveBeenCalled())
  await user.keyboard("{Control>},{/Control}")
  await screen.findByText("Version 0.1.0")
  updates.fetch.mockRejectedValueOnce("unavailable")
  await user.click(screen.getByRole("button", { name: "Look for updates" }))
  await screen.findByText("Looking for updates did not work.")
  await user.click(screen.getByRole("button", { name: "Look for updates" }))
  await screen.findByText("Trinday is up to date.")
})

test("without updates nothing about them shows", async () => {
  updates.fetch.mockResolvedValue(undefined)
  show()
  await user.keyboard("{Control>},{/Control}")
  await screen.findByRole("heading", { name: "General" })
  expect(screen.queryByText(/^Version/)).toBeNull()
})

test("in a browser signing in leaves the page, and the reason for coming back shows", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 401 })))
  history.replaceState(null, "", "/?signIn=denied")
  const api = new FakeApi()
  api.fail = "unauthenticated"
  const leave = vi.fn()
  const notice = returned()
  expect(location.search).toBe("")
  show(website(leave), api, notice)
  await screen.findByText("The sign-in was refused.")
  expect(leave).not.toHaveBeenCalled()
  await user.click(screen.getByRole("button", { name: "Sign in" }))
  expect(leave).toHaveBeenCalledWith("/auth/sign-in", false)
})

test("in a browser whoever is not signed in goes straight to the sign-in, once", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 401 })))
  const api = new FakeApi()
  api.fail = "unauthenticated"
  const leave = vi.fn()
  show(website(leave), api)
  // Replaces the page, or going back would end up here and be sent on again.
  await waitFor(() => expect(leave).toHaveBeenCalledWith("/auth/sign-in", true))
  dispatchEvent(new Event("focus"))
  await new Promise((resolve) => setTimeout(resolve, 60))
  expect(leave).toHaveBeenCalledOnce()
  expect(screen.queryByRole("button", { name: "Sign in" })).toBeNull()
})

test("a browser has no reminders, no quitting and signs out at the server", async () => {
  const fetch = vi.fn(async (_path: string, _init?: RequestInit) => Response.json({ id: "a", name: "Ada", email: "a@example.com" }))
  vi.stubGlobal("fetch", fetch)
  const shell = website()
  show(shell)
  await screen.findByRole("button", { name: "Account: Ada" })
  await user.keyboard("{Control>},{/Control}")
  await screen.findByRole("heading", { name: "General" })
  expect(screen.queryByRole("switch", { name: "Notifications" })).toBeNull()
  await shell.account!.signOut()
  expect(fetch).toHaveBeenLastCalledWith("/auth/sign-out", expect.objectContaining({ method: "POST" }))
  fetch.mockResolvedValueOnce(new Response("", { status: 502 }))
  await expect(shell.account!.signOut()).rejects.toThrow()
})

test("signing out in one tab empties the others", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ id: "a", name: "Ada", email: null })))
  const disk = new FakeDisk()
  const api = new FakeApi()
  const leave = vi.fn()
  render(<App api={api} disk={disk} retryMs={20} shell={website(leave)} />)
  await screen.findByRole("button", { name: "Account: Ada" })
  await waitFor(() => expect(disk.saved).toBeDefined())
  api.fail = "unauthenticated"
  website().account!.tellTabs!()
  await screen.findByRole("button", { name: "Sign in" })
  await waitFor(() => expect(disk.saved).toBeUndefined())
  // Whoever just signed out stays here.
  expect(leave).not.toHaveBeenCalled()
})

test("a tab whose changes nobody keeps asks before it closes", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ id: "a", name: "Ada", email: null })))
  const api = new FakeApi()
  const disk = new FakeDisk()
  disk.save = () => Promise.reject(new Error("another window owns the disk"))
  render(<App api={api} disk={disk} retryMs={20} shell={website()} />)
  await screen.findByRole("button", { name: "Account: Ada" })
  const leaves = () => dispatchEvent(new Event("beforeunload", { cancelable: true }))
  expect(leaves()).toBe(true)
  api.fail = "unavailable"
  await user.keyboard("n")
  await user.keyboard("Tea{Enter}")
  await waitFor(() => expect(leaves()).toBe(false))
})
