// Takes the pictures of the app for the start page: node site/shots.mjs. It needs Chrome and the network.
// The app is the released one from app.trinday.com. Its data is made up here, so no account is involved.
import { spawn } from "node:child_process"
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { createServer } from "node:http"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const at = (path) => fileURLToPath(new URL(path, import.meta.url))
const APP = "https://app.trinday.com"
const TZ = "Europe/Berlin"
/** A Tuesday in a week without holidays. */
const NOW = "2027-01-12T10:20:00+01:00"
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`
const [FAMILY, WORK, CLIENT] = [id(1), id(2), id(3)]
const CONNECTED = [id(11), id(12), id(13)]

/** Calendar, first day in January, from, until and more. The titles are in the texts, in this order. */
const EVENTS = [
  [WORK, 11, "09:00", "09:30", { rule: "FREQ=WEEKLY;BYDAY=MO,WE,FR" }],
  [CLIENT, 11, "10:00", "12:00", { rule: "FREQ=WEEKLY;BYDAY=MO" }],
  [FAMILY, 11, "17:00", "18:00", { rule: "FREQ=WEEKLY;BYDAY=MO" }],
  [WORK, 12, "09:00", "10:00"],
  [CLIENT, 12, "11:00", "12:30", { location: "https://meet.google.com/abc-defg-hij" }],
  [FAMILY, 12, "15:00", "16:00", { rule: "FREQ=WEEKLY;BYDAY=TU" }],
  [WORK, 13, "10:30", "12:00"],
  [CLIENT, 13, "14:00", "15:30"],
  [FAMILY, 13, "19:00", "20:30"],
  [WORK, 14, "10:00", "11:30"],
  [FAMILY, 14, "08:00", "08:45"],
  [WORK, 14, "14:00", "15:00", { location: "https://teams.microsoft.com/l/meetup-join/19%3ameeting" }],
  [CLIENT, 15, "10:00", "11:00", { rule: "FREQ=WEEKLY;BYDAY=FR" }],
  [FAMILY, 15, "16:00", "18:00"],
  [WORK, 15, "12:30", "13:30"],
  [FAMILY, 16, "10:00", "12:00", { rule: "FREQ=WEEKLY;INTERVAL=2;BYDAY=SA" }],
  [FAMILY, 17, "12:00", "14:00"],
  [WORK, 6, "13:00", "15:00"],
  [CLIENT, 7, "09:30", "11:00"],
  [WORK, 19, "13:00", "14:30"],
  [CLIENT, 20, "10:00", "12:00"],
  [FAMILY, 21, "18:00", "20:00"],
  [WORK, 26, "09:00", "12:00"],
  [FAMILY, 28, "15:30", "16:30"],
]
const event = ([calendarId, day, from, to, more], title, n) => ({
  id: id(100 + n), calendarId, title, location: "", notes: "", reminders: [10], color: null, free: false, private: false, guests: [], answer: null, rule: null, exceptions: [], version: 1,
  when: { kind: "timed", start: `2027-01-${String(day).padStart(2, "0")}T${from}`, end: `2027-01-${String(day).padStart(2, "0")}T${to}`, tz: TZ }, ...more,
})

const snapshot = (s) => ({
  calendars: [[FAMILY, "orange"], [WORK, "blue"], [CLIENT, "purple"]].map(([key, color], i) => ({ id: key, name: s.calendars[i], color, visible: true, version: 1, connection: CONNECTED[i] })),
  events: EVENTS.map((one, i) => event(one, s.events[i], i)),
  connections: ["icloud", "googleCalendar", "microsoft365"].map((provider, i) => ({ id: CONNECTED[i], provider, account: s.accounts[i], state: "ready", syncedAt: Date.parse(NOW) / 1000 - 60, refused: [], unreadable: 0, calendars: [{ id: [FAMILY, WORK, CLIENT][i], name: s.calendars[i], shared: i === 0, chosen: true }] })),
  mirrors: [[FAMILY, [WORK, CLIENT]], [WORK, [FAMILY, CLIENT]], [CLIENT, [FAMILY, WORK]]].map(([target, sources]) => ({ target, sources, titled: [], colors: {}, refused: 0 })),
  requests: 0,
})
const booking = (s) => {
  const offer = (n, minutes, kind, more) => ({
    id: id(200 + n), slug: s.offers[n][0].toLowerCase(), title: s.offers[n][0], description: s.offers[n][1], places: [{ id: id(300 + n), kind, text: "" }], minutes, lengths: [], step: 30, before: 0, after: 15, travel: null,
    notice: 1440, ahead: 60, firstDay: null, lastDay: null, perDay: null, perWeek: null, perGuest: null, notes: "optional", questions: [], eventTitle: "", thanks: "", redirect: "", confirm: false, active: true, scheduleId: id(20), calendarId: WORK, ...more,
  })
  return {
    site: APP, page: { handle: "lena", name: s.person, ignored: [], notify: true, lang: "de" },
    schedules: [{ id: id(20), name: s.schedule, tz: TZ, home: "", weekly: [[[540, 720], [780, 1020]], [[540, 1020]], [[540, 720]], [[540, 1020]], [[540, 900]], [], []], days: {} }],
    offers: [offer(0, 30, "meet"), offer(1, 60, "teams"), offer(2, 90, "guest", { travel: { most: 45 } })], bookings: [], mail: true, email: "lena@example.org",
  }
}

/** The pictures: address and the event to open. */
const SHOTS = {
  week: ["/week/2027-01-12"],
  month: ["/month/2027-01-12"],
  event: ["/week/2027-01-12", 5],
  hours: [`/bookings/hours/${id(20)}`],
  "phone-week": ["/week/2027-01-12"],
  "phone-month": ["/month/2027-01-12"],
  "phone-event": ["/day/2027-01-12", 5],
  "phone-hours": [`/bookings/hours/${id(20)}`],
}

let words
const server = createServer(async (request, response) => {
  const { pathname } = new URL(request.url, "http://localhost")
  const json = (value) => response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(value))
  if (pathname === "/auth/account") return json({ id: id(9), name: words.person, email: "lena@example.org" })
  if (pathname === "/api/session") return json({ workspaceId: id(8) })
  if (pathname.endsWith("/snapshot")) return json(snapshot(words))
  if (pathname.endsWith("/plan")) return json({ plan: "pro", set: { buffers: true, travel: true, questions: true, teams: false, syncedCalendars: null, offers: null } })
  if (pathname.endsWith("/booking")) return json(booking(words))
  if (pathname.endsWith("/live")) return void response.writeHead(200, { "content-type": "text/event-stream" }).write("\n")
  if (/^\/(api|auth)\//.test(pathname)) return response.writeHead(404, { "content-type": "application/json" }).end('{"error":"notFound"}')
  // Every other address is the page of the app itself.
  const [, asset = ""] = pathname.match(/^\/assets\/([\w@.-]+)$/) ?? []
  const file = await fetch(asset ? `${APP}/assets/${encodeURIComponent(asset)}` : `${APP}/`)
  response.writeHead(file.status, { "content-type": file.headers.get("content-type") ?? "" }).end(Buffer.from(await file.arrayBuffer()))
}).listen(0, "127.0.0.1")
await new Promise((resolve) => server.once("listening", resolve))
const base = `http://127.0.0.1:${server.address().port}`

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const work = mkdtempSync(join(tmpdir(), "shots-"))
const chrome = spawn(process.env.CHROME ?? "google-chrome", ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${work}`, "--hide-scrollbars", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] })
const [, browserUrl, host] = await new Promise((resolve) => chrome.stderr.on("data", (text) => { const found = String(text).match(/(ws:\/\/([\d.:]+)\/\S+)/); if (found) resolve(found) }))

/** Talks to the browser or one of its pages. */
async function connect(url, onEvent) {
  const socket = new WebSocket(url), waiting = new Map()
  await new Promise((resolve) => { socket.onopen = resolve })
  let last = 0
  socket.onmessage = ({ data }) => {
    const { id, result, method, params } = JSON.parse(data)
    const answer = waiting.get(id)
    waiting.delete(id)
    if (typeof answer === "function") answer(result)
    else if (method) onEvent?.(method, params)
  }
  return (method, params = {}) => new Promise((resolve) => { waiting.set(++last, resolve); socket.send(JSON.stringify({ id: last, method, params })) })
}
const browser = await connect(browserUrl)

const only = process.argv[2]
const failures = []
async function shoot(lang, name) {
  const [path, open] = SHOTS[name]
  const [width, height] = name.startsWith("phone") ? [390, 780] : [1360, 850]
  // Each picture has a browser of its own, or the app would find what another one stored.
  const { browserContextId } = await browser("Target.createBrowserContext")
  const { targetId } = await browser("Target.createTarget", { url: "about:blank", browserContextId })
  const send = await connect(`ws://${host}/devtools/page/${targetId}`, (method, params) => {
    if (method === "Runtime.exceptionThrown") failures.push(`${lang}-${name}: ${params.exceptionDetails.exception?.description}`)
  })
  const run = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.value
  await send("Runtime.enable")
  await send("Page.enable")
  await send("Emulation.setTimezoneOverride", { timezoneId: TZ })
  await send("Emulation.setLocaleOverride", { locale: lang })
  await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: width < 700 })
  // The clock starts on the same day every time.
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `{
    const Real = Date, ahead = ${Date.parse(NOW)} - Real.now()
    globalThis.Date = class extends Real { constructor(...all) { all.length ? super(...all) : super(Real.now() + ahead) } static now() { return Real.now() + ahead } }
    localStorage.setItem("settings", JSON.stringify({ language: "${lang}", theme: "light", tz: "${TZ}", hour: 54, hiddenHolidays: ["DE"], preview: false }))
  }` })
  await send("Page.navigate", { url: base + path })
  await wait(4500)
  if (open !== undefined) {
    const title = words.events[open]
    // The title goes along as a value, never as a part of the code.
    const { result: page } = await send("Runtime.evaluate", { expression: "document" })
    const { result: found } = await send("Runtime.callFunctionOn", { objectId: page.objectId, arguments: [{ value: title }], returnByValue: true, functionDeclaration: `function (title) {
      const event = [...this.querySelectorAll("[data-key]")].find((element) => element.textContent.includes(title))
      if (!event) return null
      const { x, y, width } = event.getBoundingClientRect()
      return [x + width / 2, y + 12]
    }` })
    const box = found.value
    if (!box) failures.push(`${lang}-${name}: no ${title}`)
    else for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: box[0], y: box[1], button: "left", clickCount: 1 })
    await wait(900)
    // Otherwise the title is marked.
    await run("document.activeElement?.blur()")
    await wait(200)
  }
  const { data } = await send("Page.captureScreenshot", { format: "webp", quality: 88 })
  writeFileSync(at(`src/assets/app/${lang}-${name}.webp`), Buffer.from(data, "base64"))
  await browser("Target.disposeBrowserContext", { browserContextId })
}

mkdirSync(at("src/assets/app"), { recursive: true })
for (const file of readdirSync(at("src/texts")).sort()) {
  const lang = file.replace(".json", "")
  words = JSON.parse(readFileSync(at(`src/texts/${file}`), "utf8")).shots
  await Promise.all(Object.keys(SHOTS).filter((name) => !only || `${lang}-${name}`.includes(only)).map((name) => shoot(lang, name)))
}
server.closeAllConnections()
server.close()
await new Promise((resolve) => { chrome.once("exit", resolve); chrome.kill() })
rmSync(work, { recursive: true, force: true, maxRetries: 5 })
if (failures.length) { console.error(failures.join("\n")); process.exit(1) }
