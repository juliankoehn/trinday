import { readFileSync } from "node:fs"

export const APP = "https://app.trinday.com"
/** Opens on creating an account. Whoever is signed in already sees their calendar. */
export const NEW = `${APP}/?new`
export const CODE = "https://github.com/juliankoehn/trinday"
/** Where administrators approve us at Microsoft. */
export const APPROVE = "https://app.trinday.com/auth/calendar/microsoft/approve"
export const LINUX = `${CODE}/releases/latest`
const INSTALL = "curl -fsSL https://trinday.com/install.sh | sh"

// The marks of the services are those of the app, so they are kept in one place.
const brands = readFileSync(new URL("../../apps/ui/src/parts/brands.tsx", import.meta.url), "utf8")
export const mark = (name) => {
  const [, color, path] = brands.match(new RegExp(`^  ${name}: \\["(#\\w+)", "([^"]+)"\\]`, "m"))
  return `<svg viewBox="0 0 24 24" fill="${color}" aria-hidden="true"><path d="${path}"/></svg>`
}

export const logo = `<svg viewBox="100 132 312 248" aria-hidden="true"><rect x="100" y="132" width="192" height="72" rx="24" fill="#1b1f24"/><rect x="164" y="220" width="248" height="72" rx="24" fill="#c8410b"/><rect x="100" y="308" width="136" height="72" rx="24" fill="#1b1f24"/></svg>`
/** Puts values into the {places} of a text. */
export const fill = (text, values) => text.replace(/\{(\w+)\}/g, (place, name) => values[name] ?? place)
export const clock = (h) => `${String(Math.floor(h)).padStart(2, "0")}:${String(Math.round((h % 1) * 60)).padStart(2, "0")}`

/** Each month, and each month when paid by the year. */
export const PRICES = [[0, 0], [6, 5], [12, 10]]

/** Lines of the real code: the comment from recur.rs, and the word that the app writes in this language. */
const excerpt = (lang) => {
  const { busy } = JSON.parse(readFileSync(new URL(`../../crates/app/locales/${lang}.json`, import.meta.url), "utf8"))
  if (!busy) throw new Error(`crates/app/locales/${lang}.json has no word for "busy"`)
  return `<pre class="code"><i>/// When the event takes time from the user between
/// two moments, without saying what it is.</i>
"busy": <em>"${busy}"</em></pre>`
}

/** The parts that several pages share, in the language of the words. */
export const parts = (t, lang) => {
  /* The stage: three calendars, and what each of them shows of the others. */
  const PLANES = ["fam", "job", "client"].map((kind, i) => [kind, t.planes[i]])
  const TITLES = t.events
  const EVENTS = [
    ["fam", 1, 15, 17, "a"], ["job", 3, 10, 12, "b"], ["client", 2, 12.5, 14.5, "c"],
    ["job", 0, 9, 10], ["fam", 3, 16, 17.5], ["client", 4, 14, 15], ["job", 1, 9, 10],
    ["job", 2, 9, 10], ["fam", 0, 16.5, 18], ["client", 0, 12, 14], ["job", 4, 10, 11.5], ["fam", 4, 16, 17], ["client", 3, 13, 14], ["job", 1, 11, 12.5],
  ].map(([kind, d, s, t, star], i) => ({ kind, d, s, t, star, title: TITLES[i] }))
  const off = (d) => (d === 0 || d === 4 ? " off" : "")
  const place = ({ d, s, t }) => `--d:${d};--s:${s};--t:${t}`
  const world = () => `<div class="world" aria-hidden="true">
  <div class="frame"><div class="side"><b>${t.calendars}</b>${PLANES.map(([kind, name]) => `<span class="${kind}"><i></i>${name}</span>`).join("")}</div><div class="grid">${t.days.map((day, d) => `<span class="dayname${off(d)}" style="--d:${d}">${day} <b>${11 + d}</b></span>`).join("")}</div>${[9, 10, 11, 12, 13, 14, 15, 16, 17].map((h) => `<span class="hour" style="top:${40 + (h - 8) * 44}px">${clock(h)}</span>`).join("")}</div>
  ${PLANES.map(([kind, name], i) => `<div class="plane"><div class="sheet ${kind}">${t.days.map((day, d) => `<span class="dayname${off(d)}" style="--d:${d}">${day}</span>`).join("")}</div><div class="tag ${kind}">${name}</div>
  ${EVENTS.map((event) => {
    if (event.kind === kind) return `<div class="e ${kind}${event.star ? " star" : ""}${off(event.d)}"${event.star ? ` data-star="${event.star}"` : ""} style="${place(event)}"><b>${event.title}</b>${clock(event.s)}</div>`
    const gap = (i - PLANES.findIndex(([other]) => other === event.kind)) * 230
    if (!event.star) return `<div class="e busy${off(event.d)}" style="${place(event)}"><b>${t.busy}</b>${clock(event.s)}</div>`
    return `<div class="beam ${event.kind}" data-beam="${event.star}" style="${place(event)};transform:rotateX(${gap > 0 ? 90 : -90}deg)"></div><div class="ring ${event.kind}" style="${place(event)}"></div><div class="e busy" data-of="${event.star}" data-gap="${gap}" style="${place(event)}"><b>${t.busy}</b>${clock(event.s)}<div class="skin ${event.kind}"><b>${event.title}</b>${clock(event.s)}</div></div>`
  }).join("")}</div>`).join("\n")}
  </div>`

  const DOTS = `<svg viewBox="0 0 12 20" fill="currentColor" aria-hidden="true"><circle cx="3" cy="3" r="1.6"/><circle cx="9" cy="3" r="1.6"/><circle cx="3" cy="10" r="1.6"/><circle cx="9" cy="10" r="1.6"/><circle cx="3" cy="17" r="1.6"/><circle cx="9" cy="17" r="1.6"/></svg>`
  /** Calendars side by side. Each entry can be moved, and its copies follow. */
  const pair = (columns, entries) => `<div class="pair">
  ${columns.map(([, name, account, brand], i) => `<div class="head" style="grid-column:${i + 2}">${mark(brand)}<div><strong>${name}</strong><span>${account}</span></div></div>`).join("")}
  <div class="axis" aria-hidden="true">${[9, 10, 11, 12, 13, 14].map((h, n) => `<i style="--n:${n}">${clock(h)}</i>`).join("")}</div>
  ${columns.map(([kind], i) => `<div class="col" style="grid-column:${i + 2}">${entries.map(([key, owner, title, s, l, min, max]) => {
    const time = `<span data-time>${clock(s)}–${clock(s + l)}</span>`
    return owner === kind
      ? `<div class="slot ${kind} grab" data-key="${key}" data-min="${min}" data-max="${max}" data-length="${l}" tabindex="0" role="slider" aria-label="${title}, ${t.move}" aria-orientation="vertical" aria-valuemin="${min}" aria-valuemax="${max}" aria-valuenow="${s}" aria-valuetext="${clock(s)} ${t.script.to} ${clock(s + l)}" style="--s:${s};--l:${l}"><b>${title}</b>${time}${DOTS}</div>`
      : `<div class="slot busy" data-copy="${key}" style="--s:${s};--l:${l}"><b>${t.busy}</b>${time}</div>`
  }).join("")}</div>`).join("")}
  <p class="fine">${t.hint}</p></div>`

  const freelance = () => pair(
    [["own", t.accounts[0], "iCloud", "icloud"], ["job", t.accounts[1], "Google", "googleCalendar"], ["client", t.accounts[2], "Microsoft 365", "microsoft365"]],
    [["tax", "own", t.jobs[0], 9, 1, 9, 9.25], ["offer", "job", t.jobs[1], 10.5, 1, 10.25, 10.75], ["sprint", "client", t.jobs[2], 12, 1.5, 11.75, 12.5]])

  const proof = () => `<section class="wrap part proof">
  <div><h2>${t.proof.title}</h2>
  <p class="lead">${t.proof.text}</p>
  ${excerpt(lang)}
  <p class="fine" style="margin-top:14px">${fill(t.proof.read, { recur: `<a href="${CODE}/blob/main/crates/domain/src/recur.rs">recur.rs</a>`, words: `<a href="${CODE}/blob/main/crates/app/locales/${lang}.json">${lang}.json</a>` })}</p></div>
  <div class="sides"><div class="full"><h3>${t.proof.event}</h3><dl>${t.proof.rows.map(([name, value]) => `<div><dt>${name}</dt><dd>${value}</dd></div>`).join("")}</dl></div>
  <div class="less" aria-hidden="true"><h3 style="text-align:right">${t.busy}</h3><dl style="text-align:right"><div><dt></dt><dd>${t.proof.rows[0][1]}</dd></div>${["", ";width:78%", ";width:44%"].map((width) => `<div><dt></dt><dd><i class="gone" style="margin-left:auto${width}"></i></dd></div>`).join("")}</dl></div>
  <span class="edge"></span><input type="range" min="0" max="100" value="58" aria-label="${t.proof.range}"></div>
  </section>`

  const booking = () => `<div class="book"><div class="guest"><h3>${t.script.kinds[0]}</h3><p>${t.booking.when}</p><div class="times">${[10, 10.5, 11, 11.5, 12, 14.5, 17, 17.5].map((h) => `<button type="button" value="${h}" aria-pressed="false">${clock(h)}</button>`).join("")}</div><p class="state lead" aria-live="polite">${t.booking.pick}</p></div>
  <div class="mine"><h3>${t.booking.day}</h3><div class="lane">${[9, 11, 13, 15, 17].map((n) => `<i style="--n:${n}">${clock(n)}</i>`).join("")}
  <div class="e job short" style="--s:9;--t:10"><b>${t.booking.team}</b>09:00</div><div class="e busy short road" style="--s:12.5;--t:13"><b>${t.booking.travel}</b></div><div class="e client short" style="--s:13;--t:14"><b>${t.booking.visit}</b>13:00</div><div class="e busy short road" style="--s:14;--t:14.5"><b>${t.booking.travel}</b></div><div class="e fam" style="--s:15;--t:17"><b>${t.booking.kids}</b>15:00–17:00</div></div></div></div>`

  const strip = () => `<div class="works">${[["icloud", "iCloud"], ["googleCalendar", t.google], ["microsoft365", "Microsoft 365"], ["nextcloud", "Nextcloud"], ["caldav", "CalDAV"]].map(([brand, name]) => `<div>${mark(brand)}${name}</div>`).join("")}</div>`

  const start = (more = "") => `<div class="acts"><a class="btn main" href="${NEW}">${t.start}</a>${more}</div>`

  const questions = ({ title, list }) => `<section class="wrap part ask"><h2>${title}</h2><div>${list.map(([question, answer]) => `<details><summary>${question}</summary><p>${answer}</p></details>`).join("")}</div></section>`

  const end = (lines = t.end) => `<section class="wrap part end"><h2 class="bars">${lines.map((line, i) => `<span class="bar ${["fam", "job", "own"][i]}">${line}</span>`).join(" ")}</h2><div class="acts"><a class="btn main" href="${NEW}">${t.start}</a><a class="btn" href="${LINUX}">${t.linux}</a><p class="fine">${t.noCard}</p></div><p class="fine shell">${t.terminal} <code>${INSTALL}</code></p></section>`

  const plans = () => `<fieldset class="term" aria-label="${t.prices.term}"><label><input type="radio" name="term" value="month" checked>${t.prices.monthly}</label><label><input type="radio" name="term" value="year">${t.prices.yearly}</label></fieldset>
  <div class="plans">${t.prices.plans.map(([name, text, action, points], i) => {
    const [month, year] = PRICES[i], best = i === 1
    return `<div class="plan${best ? " best" : ""}"><h3>${name}</h3><p>${text}</p><div class="cost"><b${month ? ` data-month="${month}" data-year="${year}"` : ""}>${fill(t.script.money, { n: month })}</b><span>${i === 2 ? t.prices.perPerson : month ? t.prices.perMonth : t.prices.forever}<br>${month ? t.script.month : t.prices.free}</span></div><a class="btn${best ? " main" : ""}" href="${NEW}">${action}</a><ul class="ticks">${points.map((point) => `<li>${point}</li>`).join("")}</ul></div>`
  }).join("")}</div>
  <p class="fine" style="margin-top:36px;max-width:none">${t.prices.net}</p>
  <div class="self"><div><h3>${t.prices.own}</h3><p style="margin-top:8px;color:var(--mute)">${t.prices.ownText}</p></div><a class="btn" href="${CODE}/blob/main/deploy/README.md">${t.prices.guide}</a></div>`

  return { world, pair, freelance, proof, booking, strip, start, questions, end, plans }
}
