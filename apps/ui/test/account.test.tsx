import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import { dayOf, now } from "../src/dates"
import type { Account, Accounts, Shell } from "../src/shell"
import { A, B, event, FakeApi, FakeDisk } from "./fake-api"

const today = dayOf(now())
const when = { kind: "timed" as const, start: `${today}T09:00`, end: `${today}T10:00`, tz: "Europe/Berlin" }
const user = userEvent.setup()
let api: FakeApi
let disk: FakeDisk
let browser: { finish: (account?: Account) => void; fail: (reason: string) => void }
let accounts: { [K in keyof Accounts]: ReturnType<typeof vi.fn<Accounts[K]>> }
let shell: Shell

beforeEach(() => {
  localStorage.clear()
  api = new FakeApi()
  disk = new FakeDisk()
  accounts = {
    current: vi.fn<Accounts["current"]>(async () => (api.fail === "unauthenticated" ? null : { id: "a", name: "Ada Lovelace", email: "a@example.com", kept: true })),
    picture: vi.fn<Accounts["picture"]>(async () => null),
    signIn: vi.fn<Accounts["signIn"]>(
      () =>
        new Promise((resolve, reject) => {
          browser = {
            finish: (account = { id: "a", name: "Ada Lovelace", email: "a@example.com", kept: true }) => {
              api.fail = undefined
              resolve(account)
            },
            fail: reject,
          }
        }),
    ),
    cancel: vi.fn<Accounts["cancel"]>(() => browser.fail("cancelled")),
    signOut: vi.fn<Accounts["signOut"]>(async () => void (api.fail = "unauthenticated")),
  }
  shell = { plan: vi.fn(), background: vi.fn(), quit: vi.fn(), onShow: () => () => {}, account: accounts }
})
const show = () => render(<App api={api} disk={disk} retryMs={20} shell={shell} />)
const button = (name: string) => screen.findByRole("button", { name })
const settings = async () => {
  await user.keyboard("{Control>},{/Control}")
  await user.click(await button("Account"))
}

test("without a session there is a page to sign in, and the calendar follows", async () => {
  api.fail = "unauthenticated"
  show()
  await user.click(await button("Sign in"))
  expect(screen.getByText("Continue in your browser.")).toBeTruthy()
  browser.finish()
  await button("Persönlich")
  expect(screen.queryByRole("button", { name: "Sign in" })).toBeNull()
})

test("keys of the calendar do nothing on the page to sign in", async () => {
  api.fail = "unauthenticated"
  show()
  await button("Sign in")
  await user.keyboard("n")
  await user.click(await button("Sign in"))
  browser.finish()
  await button("Persönlich")
  expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull()
})

test("cancelling says nothing, a failure says why", async () => {
  api.fail = "unauthenticated"
  show()
  await user.click(await button("Sign in"))
  await user.click(await button("Cancel"))
  await button("Sign in")
  expect(screen.queryByText(/^The sign-in/)).toBeNull()
  await user.click(await button("Sign in"))
  browser.fail("timeout")
  await screen.findByText("The sign-in took too long.")
})

test("opening the browser again leaves the first attempt behind", async () => {
  api.fail = "unauthenticated"
  show()
  await user.click(await button("Sign in"))
  const first = browser
  await user.click(await button("Open browser again"))
  first.fail("cancelled")
  await waitFor(() => expect(accounts.signIn).toHaveBeenCalledTimes(2))
  expect(screen.getByText("Continue in your browser.")).toBeTruthy()
})

test("an ended session keeps the calendar and sends what waited after signing in", async () => {
  api.events.set(A, event(A, { title: "Known", when, version: 1 }))
  show()
  await screen.findByText("Known")
  api.fail = "unauthenticated"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Waiting{Enter}")
  expect((await screen.findByText(/^Signed out/)).textContent).toMatch(/1 change/)
  expect(screen.getByText("Known")).toBeTruthy()
  await user.click(await button("Sign in"))
  browser.finish()
  await waitFor(() => expect([...api.events.values()].map((e) => e.title).sort()).toEqual(["Known", "Waiting"]))
  await waitFor(() => expect(screen.queryByText(/^Signed out/)).toBeNull())
})

test("changes of another account are neither sent nor dropped without asking", async () => {
  show()
  await button("Persönlich")
  api.fail = "unauthenticated"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Private{Enter}")
  await user.click(await button("Sign in"))
  api.workspace = "other"
  browser.finish()
  await button("Discard and continue")
  expect(screen.queryByText("Private")).toBeNull()
  expect(disk.saved?.queue).toHaveLength(1)
  expect(api.requests).toEqual([])
  await user.click(await button("Discard and continue"))
  await button("Persönlich")
  expect(api.requests).toEqual([])
  await waitFor(() => expect(disk.saved).toMatchObject({ workspace: "other", queue: [] }))
})

test("signing out removes everything from the device", async () => {
  api.events.set(A, event(A, { title: "Known", when, version: 1 }))
  show()
  await screen.findByText("Known")
  await settings()
  await screen.findByText("a@example.com")
  await user.click(await button("Sign out"))
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Sign out" }))
  await button("Sign in")
  expect(disk.saved).toBeUndefined()
  expect(shell.plan).toHaveBeenLastCalledWith([])
  api.announce(B)
  await new Promise((resolve) => setTimeout(resolve, 50))
  expect(disk.saved).toBeUndefined()
})

test("signing out warns about changes the server does not have", async () => {
  show()
  await button("Persönlich")
  api.fail = "unavailable"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Waiting{Enter}")
  await settings()
  await user.click(await button("Sign out"))
  expect(within(await screen.findByRole("alertdialog")).getByText(/One change is not on the server yet/)).toBeTruthy()
})

test("when the keyring fails, the user stays signed in with everything in place", async () => {
  accounts.signOut.mockRejectedValue("failed")
  show()
  await button("Persönlich")
  await settings()
  await user.click(await button("Sign out"))
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Sign out" }))
  await screen.findByText(/Signing out is not possible/)
  expect(disk.saved).toBeDefined()
})

test("there is no account section without a shell", async () => {
  render(<App api={api} retryMs={20} />)
  await button("Persönlich")
  await user.keyboard("{Control>},{/Control}")
  await button("Events")
  expect(screen.queryByRole("button", { name: "Account" })).toBeNull()
})

test("a copied event can be pasted by the same person, but not by someone else", async () => {
  const session = async (workspace: string) => {
    api.fail = "unauthenticated"
    window.dispatchEvent(new Event("focus"))
    await user.click(await button("Sign in"))
    api.workspace = workspace
    browser.finish()
    await waitFor(() => expect(screen.queryByText(/^Signed out/)).toBeNull())
  }
  api.events.set(A, event(A, { title: "Known", when, version: 1 }))
  show()
  ;(await screen.findByText("Known")).closest<HTMLElement>("[data-key]")!.focus()
  await user.keyboard("{Control>}c{/Control}")
  await session("ws")
  await user.keyboard("{Control>}v{/Control}")
  await waitFor(() => expect(api.events.size).toBe(2))
  await session("other")
  await user.keyboard("{Control>}v{/Control}")
  await new Promise((resolve) => setTimeout(resolve, 50))
  expect(api.requests).toHaveLength(1)
})

test("nobody is reminded of events of another account", async () => {
  const soon = new Date(Date.now() + 3_600_000).toISOString().slice(0, 16)
  const later = new Date(Date.now() + 7_200_000).toISOString().slice(0, 16)
  api.user = "a"
  api.events.set(A, event(A, { title: "Known", when: { kind: "timed", start: soon, end: later, tz: "UTC" }, reminders: [10], version: 1 }))
  show()
  await waitFor(() => expect(vi.mocked(shell.plan).mock.lastCall![0]).toHaveLength(1))
  api.fail = "unauthenticated"
  await user.keyboard("n")
  await user.type(await screen.findByRole("textbox", { name: "Title" }), "Private{Enter}")
  await user.click(await button("Sign in"))
  Object.assign(api, { user: "b", workspace: "other" })
  browser.finish()
  await button("Discard and continue")
  await waitFor(() => expect(shell.plan).toHaveBeenLastCalledWith([]))
  api.fail = "unavailable"
  window.dispatchEvent(new Event("focus"))
  await new Promise((resolve) => setTimeout(resolve, 60))
  expect(screen.getByRole("button", { name: "Discard and continue" })).toBeTruthy()
  expect(screen.queryByText("Known")).toBeNull()
})

test("the account sits at the bottom of the bar and leads to its settings and to signing out", async () => {
  show()
  const trigger = await button("Account: Ada Lovelace")
  expect(trigger.textContent).toBe("AL")
  await user.click(trigger)
  const menu = await screen.findByRole("menu")
  within(menu).getByText("a@example.com")
  await user.click(within(menu).getByRole("menuitem", { name: "Settings" }))
  expect((await button("Account")).getAttribute("aria-current")).toBeTruthy()
  await user.click(trigger)
  await user.click(await screen.findByRole("menuitem", { name: "Sign out" }))
  await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Sign out" }))
  await button("Sign in")
  expect(accounts.signOut).toHaveBeenCalledOnce()
})

test("after the session ended, the account menu offers to sign in", async () => {
  api.events.set(A, event(A, { title: "Known", when, version: 1 }))
  show()
  await button("Account: Ada Lovelace")
  api.fail = "unauthenticated"
  window.dispatchEvent(new Event("focus"))
  await user.click(await button("Account: Signed out"))
  await user.click(await screen.findByRole("menuitem", { name: "Sign in" }))
  await waitFor(() => expect(accounts.signIn).toHaveBeenCalledOnce())
})
