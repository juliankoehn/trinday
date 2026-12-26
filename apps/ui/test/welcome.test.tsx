import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, expect, test, vi } from "vitest"
import { App } from "../src/App"
import type { Connection } from "../src/api"
import { returnedGrant, type Shell, takeGrant } from "../src/shell"
import { A, CLOUD, event, FakeApi, FakeDisk } from "./fake-api"

const user = userEvent.setup()
let api: FakeApi
let shell: Shell
const google: Connection = { id: CLOUD, provider: "googleCalendar", account: "ada@example.com", state: "ready", syncedAt: 1, refused: [], unreadable: 0 }
beforeEach(() => {
  localStorage.clear()
  localStorage.setItem("settings", JSON.stringify({ hiddenHolidays: ["DE"] }))
  api = new FakeApi()
  takeGrant()
  const who = { id: "a", name: "Ada Lovelace", email: "a@example.com", kept: true }
  shell = {
    account: { current: async () => who, picture: async () => null, signIn: async () => who, cancel: () => {}, signOut: async () => {} },
    grants: { begin: async () => {}, finish: vi.fn(async () => void api.connections.push(google)) },
  }
})
const show = () => render(<App api={api} disk={new FakeDisk()} retryMs={20} shell={shell} />)
const button = (name: string | RegExp) => screen.findByRole("button", { name })
const WELCOME = "Welcome! Which calendars do you use?"

test("someone new connects a calendar, picks a place and gets a booking page", async () => {
  show()
  await screen.findByRole("heading", { name: WELCOME })
  await user.click(await button(/^iCloud/))
  await user.type(screen.getByLabelText("Apple Account (email)"), "a@example.com")
  await user.type(screen.getByLabelText(/App-specific password/), "abcd")
  await user.click(await button("Connect"))
  await screen.findByRole("heading", { name: "a@example.com" })
  await user.click(await button("All calendars"))
  await button(/^iCloud.*a@example.com.*Connected/)
  await user.click(await button("Next"))
  await screen.findByRole("heading", { name: "How new events start" })
  await user.click(await button("Next"))
  const name = await screen.findByLabelText("Your name")
  expect((name as HTMLInputElement).value).toBe("Ada Lovelace")
  await user.click(await button("Create page"))
  await user.click(await button("Add the first booking type"))
  expect(location.pathname).toBe("/bookings/offers/new")
  expect(localStorage.getItem("welcome")).toBe("done")
  expect(api.setup.page?.handle).toBe("ada-lovelace")
})

test("coming back from Google goes on where it was", async () => {
  localStorage.setItem("welcome", "calendars")
  history.replaceState(null, "", "/settings/integrations/googleCalendar?connect=finish")
  returnedGrant()
  show()
  await screen.findByRole("heading", { name: "ada@example.com" })
  expect(shell.grants!.finish).toHaveBeenCalledTimes(1)
  await user.click(await button("Next"))
  const place = await screen.findByRole("combobox", { name: "Location for new events" })
  await user.click(place)
  await screen.findByRole("option", { name: "Google Meet" })
})

test("setting up can be skipped, and does not come back", async () => {
  const { unmount } = show()
  await user.click(await button("Skip setup"))
  await button("Persönlich")
  unmount()
  show()
  await button("Persönlich")
  expect(screen.queryByRole("heading", { name: WELCOME })).toBeNull()
})

test("whoever has events, or comes with an invitation, goes on as before", async () => {
  api.events.set(A, event(A))
  show()
  await button("Persönlich")
  await waitFor(() => expect(screen.queryByRole("heading", { name: WELCOME })).toBeNull())
})

test("without a connection the booking page says so and tries again", async () => {
  localStorage.setItem("welcome", "page")
  api.booking = vi.fn(api.booking.bind(api)).mockRejectedValueOnce(new Error("away"))
  show()
  await screen.findByRole("alert")
  await user.click(await button("Try again"))
  await screen.findByLabelText("Your name")
})
