import { APPROVE, CODE, mark, parts } from "./parts.mjs"

/** What is on each page. Every text comes from the file of the language. */
export const pages = (t, lang) => {
  const { booking, end, freelance, pair, plans, proof, questions, start, strip, world } = parts(t, lang)
  const p = t.pages
  /** [What is missing] is marked until somebody fills it in. */
  const missing = (text) => text.replace(/\[[^\]]+\]/g, "<mark>$&</mark>")
  const intro = ({ title, lead }, more, rest = "") => `<section class="wrap intro"><h1>${title}</h1><p class="lead">${lead}</p>${more}${rest}</section>`
  const split = ({ title, text }, rest = "") => `<section class="wrap part"><div class="two"><h2>${title}</h2><p class="lead">${text}</p></div>${rest}</section>`
  const steps = ({ title, steps }) => `<section class="wrap part"><h2>${title}</h2><ol class="steps">${steps.map(([name, text]) => `<li><h3>${name}</h3><p>${text}</p></li>`).join("")}</ol></section>`
  const to = (page, name, main = "") => `<a class="btn${main}" href="${p[page].path}">${name}</a>`

  const { hero, captions, bits, quick } = p.home
  const bit = (i, show, wide = "") => `<div class="bit${wide}"><h3>${bits[i][0]}</h3><p>${bits[i][1]}</p><div class="show">${show}</div></div>`
  // The app itself, one picture per view. A phone gets its own pictures, because the large ones are not readable there.
  const picture = (view, alt) => `<picture><source media="(max-width: 640px)" srcset="/app/${lang}-phone-${view}.webp" width="780" height="1560"><img src="/app/${lang}-${view}.webp" width="2720" height="1700" alt="${alt}" loading="lazy" decoding="async"></picture>`
  const app = () => `<section class="wrap part app"><div class="two"><h2>${p.home.app.title}</h2><p class="lead">${p.home.app.text}</p></div>
<fieldset class="term" aria-label="${p.home.app.choose}">${p.home.app.views.map(([view, name], i) => `<label><input type="radio" name="view" value="${view}"${i ? "" : " checked"}>${name}</label>`).join("")}</fieldset>
<div class="shots">${p.home.app.views.map(([view, , line, alt]) => `<figure class="shot" data-view="${view}">${picture(view, alt)}<figcaption>${line}</figcaption></figure>`).join("")}</div></section>`

  const home = `<section class="stage"><div class="scene">${world()}<div class="say">
<div class="first"><h1>${hero.title}</h1>
<p class="lead">${hero.lead}</p>
${start(to("sync", hero.more))}
<p class="fine">${hero.fine}</p></div>
${captions.map(([title, text], i) => `<div class="cap${text ? "" : " last"}"><h2>${title}</h2>${text ? `<p class="lead">${text}</p>` : ""}</div>`).join("\n")}
</div></div></section>
<section class="wrap part">${strip()}</section>
${app()}
<section class="wrap part"><p class="story">${p.home.story}</p></section>
${split(p.home.freelance, `${freelance()}<div class="acts">${to("freelancer", p.home.freelance.more)}</div>`)}
${proof()}
${split(p.home.booking, booking())}
<section class="wrap part"><h2>${p.home.everyDay}</h2><div class="bits">
${bit(0, `<div class="type"><span data-type='${JSON.stringify(quick).replaceAll("'", "&#39;")}'>${quick[0][0]}</span></div><div class="made"><b>${quick[0][1]}</b>${quick[0][2]}</div>`, " wide")}
${bit(1, `<div class="marks"><span>${mark("googleMeet")}</span><span>${mark("teams")}</span></div>`)}
${bit(2, `<div class="net">${p.home.offline.map(([what, state]) => `<div>${what}<span>${state}</span></div>`).join("")}</div>`)}
${bit(3, `<div class="zones">${["15:00", "09:00", "19:30"].map((time, i) => `<div><b>${time}</b><span>${p.home.cities[i]}</span></div>`).join("")}</div>`, " wide")}
</div></section>
<section class="wrap part"><div class="two"><h2>${p.home.open.title}</h2><div><p class="lead">${p.home.open.text}</p><div class="acts" style="margin-top:26px"><a class="btn" href="${CODE}">${t.code}</a>${to("open", p.home.open.more)}</div></div></div></section>
${split(p.home.prices, plans())}
${questions(p.home.questions)}
${end()}`

  const [family, work, client] = t.planes
  const [doctor, talk, review] = p.sync.events
  const sync = `${intro(p.sync, start(to("prices", t.seePrices)))}
<section class="wrap" style="padding-top:20px">${pair(
  [["fam", family, "iCloud", "icloud"], ["job", work, "Google", "googleCalendar"], ["client", client, "Microsoft 365", "microsoft365"]],
  [["doc", "fam", doctor, 9, 1, 9, 9.25], ["talk", "job", talk, 10.5, 1, 10.25, 10.75], ["review", "client", review, 12, 1.5, 11.75, 12.5]])}</section>
${steps(p.sync.how)}
${proof()}
${questions(p.sync.questions)}${end(p.sync.end)}`

  const book = `${intro(p.booking, start(to("teams", p.booking.forTeams)))}
<section class="wrap">${booking()}</section>
${split(p.booking.travel)}
${steps(p.booking.how)}
${questions(p.booking.questions)}${end(p.booking.end)}`

  const person = (name, events) => `<div class="mate"><strong>${name}</strong>${events.map(([kind, title, time]) => `<div class="e ${kind}"><b>${title}</b>${time}</div>`).join("")}</div>`
  const [call, advice] = t.script.kinds
  const teams = `${intro(p.teams, `<div class="acts"><button class="btn main" type="button" data-deal>${p.teams.act}</button>${to("prices", t.seePrices)}</div>`, `
<div class="crew">${person("Anna", [["job", advice, "09:00"], ["busy", t.busy, "15:00"]])}${person("Ben", [["busy", t.busy, "10:00"]])}${person("Cem", [["job", call, "11:00"], ["busy", t.busy, "13:00"]])}</div>`)}
${steps(p.teams.how)}
${split(p.teams.why)}
${end(p.teams.end)}`

  const open = `${intro(p.open, `<div class="acts"><a class="btn main" href="${CODE}">${t.code}</a><a class="btn" href="${CODE}/blob/main/deploy/README.md">${p.open.host}</a></div>`)}
${proof()}
${steps(p.open.how)}
${split(p.open.license)}
${end(p.open.end)}`

  const { compare } = p.prices
  const cell = (value) => ({ yes: t.yes, no: "–", any: t.any })[value] ?? value
  // What each plan has, in the order of the rows in the text.
  const HAS = ["yes yes yes", "2 any any", "1 any any", "yes yes yes", "no yes yes", "no yes yes", "yes yes yes", "no yes yes", "no no yes", "no no yes", "yes yes yes"]
  const prices = `${intro(p.prices, plans())}
<section class="wrap part"><h2>${compare.title}</h2><div class="scroll"><table><thead><tr><th></th>${t.prices.plans.map(([name]) => `<th scope="col">${name}</th>`).join("")}</tr></thead><tbody>
${compare.rows.map((name, i) => `<tr><th scope="row">${name}</th>${HAS[i].split(" ").map((value) => `<td>${cell(value)}</td>`).join("")}</tr>`).join("")}
</tbody></table></div></section>
${missing(questions(p.prices.questions))}${end()}`

  // Pages for what people search. Each answers its question before it talks about us.
  const facts = ({ title, head, rows }, source) => `<section class="wrap part"><h2>${title}</h2><div class="scroll"><table class="facts"><thead><tr><th></th>${head.map((name) => `<th scope="col">${name}</th>`).join("")}</tr></thead><tbody>
${rows.map(([name, ...values]) => `<tr><th scope="row">${name}</th>${values.map((value, i) => `<td data-of="${head[i]}">${value}</td>`).join("")}</tr>`).join("")}
</tbody></table></div><p class="fine" style="margin-top:18px">${source}</p></section>`
  const three = ([first, second, third], [one, two, more], accounts) => pair(
    [["fam", first, ...accounts[0]], ["job", second, ...accounts[1]], ["client", third, ...accounts[2]]],
    [["one", "fam", one, 9, 1, 9, 9.25], ["two", "job", two, 10.5, 1, 10.25, 10.75], ["more", "client", more, 12, 1.5, 11.75, 12.5]])
  const APPLE = ["iCloud", "icloud"], GOOGLE = ["Google", "googleCalendar"], OFFICE = ["Microsoft 365", "microsoft365"], CLOUD = ["Nextcloud", "nextcloud"]

  const forFamilies = `${intro(p.family, start(to("prices", t.seePrices)))}
<section class="wrap" style="padding-top:20px">${three(p.family.columns, p.family.events, [APPLE, OFFICE, CLOUD])}</section>
${split(p.family.why)}
${steps(p.family.how)}
${proof()}
${questions(p.family.questions)}${end(p.family.end)}`

  const outlook = `${intro(p.outlook, start(`<a class="btn" href="#steps">${p.outlook.guide}</a>`))}
${facts(p.outlook.compare, p.outlook.source)}
<div id="steps">${steps(p.outlook.first)}</div>
${steps(p.outlook.second)}
${split(p.outlook.care)}
${split(p.outlook.third, three(p.outlook.columns, p.outlook.events, [GOOGLE, OFFICE, APPLE]))}
${questions(p.outlook.questions)}${end(p.outlook.end)}`

  const calendly = `${intro(p.calendly, start(to("booking", t.menuNames.booking)))}
${facts(p.calendly.compare, p.calendly.source)}
${split(p.calendly.show, booking())}
${steps(p.calendly.how)}
${split(p.calendly.law)}
${questions(p.calendly.questions)}${end(p.calendly.end)}`

  // The week is the only view here, so nothing has to be chosen.
  const week = () => `<div class="shots"><figure class="shot">${picture("week", p.home.app.views[0][3])}</figure></div>`
  const freelancer = `${intro(p.freelancer, start(to("prices", t.seePrices)))}
<section class="wrap" style="padding-top:20px">${three(p.freelancer.columns, p.freelancer.events, [APPLE, OFFICE, GOOGLE])}</section>
${steps(p.freelancer.how)}
${split(p.freelancer.day, week())}
${split(p.freelancer.leads, `<div class="acts">${to("booking", t.menuNames.booking)}</div>`)}
${split(p.freelancer.cost)}
${questions(p.freelancer.questions)}${end(p.freelancer.end)}`

  const consultant = `${intro(p.consultant, start(to("prices", t.seePrices)))}
<section class="wrap">${booking()}</section>
${split(p.consultant.travel)}
${facts(p.consultant.offers, p.consultant.offers.note)}
${steps(p.consultant.how)}
${split(p.consultant.quiet)}
${split(p.consultant.team, `<div class="acts">${to("teams", t.menuNames.teams)}</div>`)}
${questions(p.consultant.questions)}${end(p.consultant.end)}`

  // What we promise about safety, and what we cannot promise yet.
  const security = `${intro(p.security, `<div class="acts"><a class="btn main" href="#report">${p.security.report}</a><a class="btn" href="${CODE}">${t.code}</a></div>`)}
${steps(p.security.data)}
${steps(p.security.server)}
${steps(p.security.access)}
${questions(p.security.gaps)}
<div id="report">${split(p.security.found)}</div>
${end(p.security.end)}`

  // For administrators who have to approve us at Microsoft.
  const approval = `${intro(p.approval, `<div class="acts"><a class="btn main" href="${APPROVE}">${p.approval.act}</a>${to("security", t.menuNames.security)}</div>`)}
${facts(p.approval.rights, p.approval.rights.note)}
${steps(p.approval.how)}
${questions(p.approval.questions)}
<div style="padding-bottom:var(--gap)"></div>`

  const processors = `${intro(p.processors, "")}
${facts(p.processors.list, p.processors.date)}
${split(p.processors.changes)}
${split(p.processors.contact)}
<div style="padding-bottom:var(--gap)"></div>`

  // Legal texts are paragraphs.
  const legal = ({ title, parts }) => `<section class="wrap intro legal"><h1>${title}</h1>
${parts.map(([name, ...texts]) => `<h2>${name}</h2>${texts.map((text) => `<p>${missing(text)}</p>`).join("")}`).join("\n")}</section>`

  // An address that does not exist.
  const lost = `<div style="padding-bottom:var(--gap)">${intro(p.lost, `<div class="acts">${to("home", p.lost.back, " main")}${to("sync", t.menuNames.sync)}</div>`)}</div>`

  const bodies = { home, sync, booking: book, teams, open, prices, family: forFamilies, outlook, calendly, freelancer, consultant, security, approval, processors, imprint: legal(p.imprint), privacy: legal(p.privacy), terms: legal(p.terms), lost }
  return Object.entries(bodies).map(([key, body]) => ({ key, path: p[key].path, title: p[key].meta, text: p[key].description, body, unlisted: ["imprint", "privacy", "terms", "lost"].includes(key) }))
}
