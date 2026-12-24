const all = (query, root = document) => [...root.querySelectorAll(query)]
const one = (query, root = document) => root.querySelector(query)
const clamp = (x, low = 0, high = 1) => Math.min(high, Math.max(low, x))
const part = (x, from, to) => clamp((x - from) / (to - from))
const ease = (x) => 1 - (1 - x) ** 4
const swing = (x) => (x < .5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2)
const clock = (h) => `${String(Math.floor(h)).padStart(2, "0")}:${String(Math.round((h % 1) * 60)).padStart(2, "0")}`
const still = matchMedia("(prefers-reduced-motion: reduce)").matches

const say = JSON.parse(one("#texts").textContent)
const fill = (text, values) => text.replace(/\{(\w+)\}/g, (place, name) => values[name] ?? place)

one(".burger")?.addEventListener("click", ({ currentTarget }) => currentTarget.setAttribute("aria-expanded", one(".top nav").classList.toggle("open")))

/** Runs a callback for each frame while the element is on screen. */
function whileSeen(element, frame) {
  let run = 0
  const tick = (now) => { frame(now); run = requestAnimationFrame(tick) }
  new IntersectionObserver(([{ isIntersecting }]) => {
    cancelAnimationFrame(run)
    if (isIntersecting) run = requestAnimationFrame(tick)
  }).observe(element)
}

// The start page tells one story: events from everywhere fly about, settle into three calendars, block each
// other's time, and end up in one.
const stage = one(".stage")
if (stage && !still) {
  document.documentElement.classList.add("live")
  const world = one(".world"), frame = one(".frame"), planes = all(".plane"), first = one(".first"), caps = all(".cap")
  const sheets = all(".sheet"), tags = all(".tag"), quiet = all(".e.busy:not([data-of])", world)
  const copies = all("[data-of]", world).map((el) => ({
    el, of: el.dataset.of, gap: Number(el.dataset.gap), plane: planes.indexOf(el.parentElement), skin: one(".skin", el),
    ring: el.previousElementSibling, beam: one(`[data-beam="${el.dataset.of}"]`, el.parentElement), hit: 0,
  }))
  // Where each event comes from. Always the same mess, so it can be looked after.
  let seed = 11
  const chance = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647 }
  const events = planes.flatMap((plane, i) => all(".e:not(.busy)", plane).map((el) => ({ el, plane: i })))
  events.forEach((event, i) => {
    const angle = i * 2.4, far = 170 + 300 * chance()
    Object.assign(event, { x: Math.cos(angle) * far, y: Math.sin(angle) * far * .8 + 70, z: (chance() - .45) * 420, rx: (chance() - .5) * 150, ry: (chance() - .5) * 130, rz: (chance() - .5) * 120, wait: 500 + chance() * 700, phase: chance() * 7 })
  })
  // Camera: scroll, turn, tilt, size, and how far it moves towards which point of the calendar.
  const SHOTS = [
    [0, -36, 56, 1, 0, 0, 0], [.1, -36, 56, 1, 0, 0, 0], [.2, -22, 60, 1.28, .3, -150, 90], [.3, -26, 58, 1.24, .3, -150, 90],
    [.42, -58, 64, 1.18, .5, 90, -90], [.5, -54, 62, 1.18, .5, 90, -90], [.63, 15, 58, 1.06, 1, -95, 10], [.73, 10, 56, 1.04, 1, -95, 0], [.9, 0, 0, 1, 0, 0, 0],
  ]
  const shot = (at) => {
    const next = SHOTS.findIndex(([when]) => when > at)
    if (next < 1) return SHOTS.at(next)
    const from = SHOTS[next - 1], to = SHOTS[next], t = part(at, from[0], to[0]), soft = t * t * (3 - 2 * t)
    return from.map((value, i) => value + (to[i] - value) * soft)
  }
  let at = 0, mx = 0, my = 0, tx = 0, ty = 0, born = 0
  addEventListener("pointermove", (event) => { tx = event.clientX / innerWidth - .5; ty = event.clientY / innerHeight - .5 }, { passive: true })
  const show = (el, value, shift) => { el.style.opacity = value; el.style.visibility = value > .01 ? "visible" : "hidden"; el.style.transform = `translateY(${shift}px)` }
  whileSeen(stage, (now) => {
    born ||= now
    const age = now - born
    const goal = clamp(scrollY / (stage.offsetHeight - innerHeight))
    at += (goal - at) * .14
    mx += (tx - mx) * .06; my += (ty - my) * .06
    const small = innerWidth <= 900
    // Whoever scrolls at once does not wait for the beginning.
    const hurry = part(at, .01, .08)
    const apart = Math.max(swing(part(age, 1150, 2700)), hurry)
    const flat = swing(part(at, .74, .9)), open = (1 - flat) * apart
    const [, turn, tilt, near, towards, px, py] = shot(at)
    const size = (small ? innerWidth / 640 : Math.min(innerWidth / 1440, innerHeight / 860) * .97) * (small ? 1 + (near - 1) * .5 : near)
    const end = small ? innerWidth * .9 / 468 : Math.min(innerWidth * .86 / 996, innerHeight * .64 / 480)
    const x = small ? 20 * end * flat : innerWidth * .235 * (1 - flat)
    const y = innerHeight * (small ? .29 * (1 - flat) + .04 * flat : -.015 * (1 - flat) + .1 * flat)
    const pull = small ? towards * .4 : towards
    const spin = (1 - apart) * 46
    world.style.transform = `translate(${x}px, ${y}px) scale(${size + (end - size) * flat}) rotateX(${tilt - my * 7 * (1 - flat)}deg) rotateZ(${turn + spin + mx * 8 * (1 - flat)}deg) translate(${-px * pull}px, ${-py * pull}px)`

    const time = { a: Math.max(part(age, 3100, 4100), part(at, .08, .16)), b: part(at, .33, .42), c: part(at, .54, .64) }
    // A block that lands makes its calendar dip.
    const dip = [0, 0, 0]
    for (const copy of copies) {
      const { el, of, gap, beam, ring, skin, plane } = copy
      const far = Math.abs(gap) / 230, t = part(time[of], 0, far > 1 ? 1 : .72)
      const fall = t ** 2.6
      if (t < 1) copy.hit = 0
      else copy.hit ||= now
      const since = copy.hit ? (now - copy.hit) / 1000 : 0
      const shake = copy.hit ? Math.exp(-4.5 * since) * Math.sin(since * 17) : 0
      dip[plane] -= Math.sign(gap) * shake * 30
      el.style.transform = `translateZ(${(1 - fall) * gap * open + .5 + Math.sign(gap) * Math.abs(shake) * 16}px) rotateX(${(1 - fall) * Math.sin(t * 7) * 16}deg) rotateY(${Math.sin(t * Math.PI) * 14}deg)`
      el.style.opacity = part(t, 0, .06) * (1 - part(flat, 0, .4))
      skin.style.opacity = copy.hit ? 1 - part(since, 0, .35) : 1
      const wave = copy.hit ? part(since, 0, 1.1) : 0
      ring.style.transform = `translateZ(1px) scale(${1 + ease(wave) * 2.2})`
      ring.style.opacity = wave && (1 - wave) * .8 * open
      beam.style.opacity = Math.sin(Math.PI * part(t, .02, 1)) * .95 * open + part(t, .5, 1) * .16 * open
      beam.style.height = `${Math.abs(gap) * open}px`
    }
    planes.forEach((plane, i) => { plane.style.transform = `translateZ(${(1 - i) * 230 * open + (3 - i) * .4 + dip[i] * open}px)` })

    // What lies above the calendar in question steps back.
    const second = part(at, .29, .35) * (1 - flat), third = part(at, .5, .56) * (1 - flat)
    const back = [Math.max(second, third), third, 0]
    const here = Math.max(part(age, 900, 1700), hurry)
    sheets.forEach((el, i) => { el.style.opacity = here * (1 - .72 * back[i]) * (1 - part(flat, .55, 1)) })
    tags.forEach((el) => { el.style.opacity = apart * (1 - part(flat, .4, .8)) })
    events.forEach(({ el, plane, x, y, z, rx, ry, rz, wait, phase }, i) => {
      const home = Math.max(part(age, wait, wait + 1300), hurry)
      // Beyond the goal and back, as if it snapped in.
      const loose = home === 1 ? 0 : 1 - (1 + 2.4 * (home - 1) ** 3 + 1.4 * (home - 1) ** 2)
      const drift = Math.min(1, Math.abs(loose)) * Math.sin(now / 700 + phase)
      // On the way into the one calendar they rise once more, one after the other.
      const hop = Math.sin(Math.PI * part(flat, .35 + i * .012, .8 + i * .012)) * 150
      el.style.transform = `translate3d(${x * loose + drift * 14}px, ${y * loose + drift * 10}px, ${z * loose + hop + (home < 1 ? 2 : 0)}px) rotateX(${rx * loose + drift * 8}deg) rotateY(${ry * loose + drift * 6}deg) rotateZ(${rz * loose}deg)`
      el.style.opacity = part(age, i * 25, 250 + i * 25) * (1 - .6 * back[plane])
      const star = time[el.dataset.star]
      el.style.boxShadow = star > 0 ? `0 0 0 ${2 * open * Math.min(1, star * 6)}px var(--deep)` : `0 ${18 * Math.abs(loose) + hop / 6}px ${34 * Math.abs(loose) + hop / 4}px rgb(27 31 36 / ${.16 * Math.min(1, Math.abs(loose) + hop / 150)})`
    })
    quiet.forEach((el) => { el.style.opacity = .55 * Math.max(part(age, 2300, 3000), hurry) * (1 - part(flat, 0, .4)) })
    frame.style.opacity = part(flat, .6, 1)

    const gone = part(at, .05, .11)
    show(first, 1 - gone, -60 * gone)
    const spans = [[.11, .16, .27, .31], [.34, .39, .48, .52], [.55, .6, .71, .76], [.85, .9, 2, 3]]
    caps.forEach((el, i) => { const [a, b, c, d] = spans[i]; const come = ease(part(at, a, b)), leave = part(at, c, d); show(el, come * (1 - leave), 60 * (1 - come) - 60 * leave) })
  })
}

const story = one(".story")
if (story && !still) {
  document.documentElement.classList.add("live")
  story.innerHTML = story.textContent.trim().split(/\s+/).map((word) => `<span>${word}</span>`).join(" ")
  const words = all("span", story)
  whileSeen(story, () => {
    const box = story.getBoundingClientRect()
    const read = clamp((innerHeight * .82 - box.top) / (box.height + innerHeight * .3)) * (words.length + 6)
    words.forEach((word, i) => word.style.setProperty("--on", clamp((read - i) / 5).toFixed(2)))
  })
}

// Moving an entry moves its copies in the other calendars.
for (const grab of all("[data-key]")) {
  const { key } = grab.dataset, min = Number(grab.dataset.min), max = Number(grab.dataset.max), length = Number(grab.dataset.length)
  const copies = all(`[data-copy="${key}"]`, grab.closest(".pair"))
  let start = Number(grab.getAttribute("aria-valuenow"))
  const move = (to) => {
    start = clamp(Math.round(to * 4) / 4, min, max)
    for (const el of [grab, ...copies]) {
      el.style.setProperty("--s", start)
      one("[data-time]", el).textContent = `${clock(start)}–${clock(start + length)}`
    }
    grab.setAttribute("aria-valuenow", start)
    grab.setAttribute("aria-valuetext", `${clock(start)} ${say.to} ${clock(start + length)}`)
  }
  const light = (on) => copies.forEach((copy) => copy.classList.toggle("lit", on))
  for (const type of ["pointerenter", "focus"]) grab.addEventListener(type, () => light(true))
  for (const type of ["pointerleave", "blur"]) grab.addEventListener(type, () => light(false))
  grab.addEventListener("pointerdown", (down) => {
    const from = start, hour = parseFloat(getComputedStyle(grab.parentElement).getPropertyValue("--h"))
    grab.setPointerCapture(down.pointerId)
    grab.classList.add("held")
    const drag = (event) => move(from + (event.clientY - down.clientY) / hour)
    grab.addEventListener("pointermove", drag)
    grab.addEventListener("lostpointercapture", () => { grab.classList.remove("held"); grab.removeEventListener("pointermove", drag) }, { once: true })
  })
  grab.addEventListener("keydown", (event) => {
    const step = { ArrowDown: .25, ArrowRight: .25, ArrowUp: -.25, ArrowLeft: -.25 }[event.key]
    if (!step) return
    event.preventDefault()
    move(start + step)
  })
}

const once = (element, run) => element && new IntersectionObserver(([entry], watch) => { if (entry.isIntersecting) { watch.disconnect(); run() } }, { threshold: .55 }).observe(element)

const sides = one(".sides")
if (sides) {
  const range = one("input", sides)
  let touched = false
  const cut = (value) => sides.style.setProperty("--cut", `${value}%`)
  range.addEventListener("input", () => { touched = true; cut(range.value) })
  if (!still) once(sides, () => {
    const begin = performance.now()
    const sweep = (now) => {
      if (touched) return
      const t = clamp((now - begin) / 2400), value = 96 - 82 * swing(part(t, 0, .6)) + 44 * swing(part(t, .6, 1))
      range.value = value
      cut(value)
      if (t < 1) requestAnimationFrame(sweep)
    }
    requestAnimationFrame(sweep)
  })
}

const times = one(".times")
if (times) {
  const lane = one(".lane")
  times.addEventListener("click", ({ target }) => {
    const button = target.closest("button")
    if (!button) return
    all("button", times).forEach((other) => other.setAttribute("aria-pressed", other === button))
    const start = Number(button.value)
    one(".state").textContent = fill(say.booked, { from: clock(start), to: clock(start + .5) })
    one(".new", lane)?.remove()
    const made = document.createElement("div")
    made.className = "e own short new"
    made.style.cssText = `--s:${start};--t:${start + .5}`
    made.innerHTML = `<b>${say.kinds[0]}</b>${clock(start)}`
    lane.append(made)
    if (still) return
    const from = button.getBoundingClientRect(), to = made.getBoundingClientRect()
    made.style.zIndex = 5
    made.animate([
      { transform: `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${from.width / to.width}, ${from.height / to.height})`, transformOrigin: "0 0", boxShadow: "0 24px 50px rgb(27 31 36 / .3)" },
      { transform: "none", transformOrigin: "0 0", boxShadow: "0 0 0 transparent" },
    ], { duration: 850, easing: "cubic-bezier(.16, 1, .3, 1)" })
  })
}

const typed = one("[data-type]")
if (typed && !still) {
  const made = one(".made"), lines = JSON.parse(typed.dataset.type)
  let line = 0, seen = false
  new IntersectionObserver(([entry]) => { seen = entry.isIntersecting }).observe(typed)
  const wait = (ms) => new Promise((done) => setTimeout(done, ms))
  ;(async () => {
    for (;;) {
      while (!seen) await wait(300)
      const [text, title, when] = lines[line++ % lines.length]
      made.classList.add("off")
      for (let i = 0; i <= text.length; i++) { typed.textContent = text.slice(0, i); await wait(i ? 48 : 350) }
      await wait(260)
      made.replaceChildren(Object.assign(document.createElement("b"), { textContent: title }), when)
      made.classList.remove("off")
      await wait(3200)
    }
  })()
}

all("input[name=term]").forEach((input) => input.addEventListener("change", () => all("[data-year]").forEach((cost) => {
  const from = Number(cost.textContent.replace(/\D/g, "")), to = Number(input.value === "year" ? cost.dataset.year : cost.dataset.month), begin = performance.now()
  const count = (now) => { const t = still ? 1 : clamp((now - begin) / 380); cost.textContent = fill(say.money, { n: Math.round(from + (to - from) * ease(t)) }); if (t < 1) requestAnimationFrame(count) }
  requestAnimationFrame(count)
  cost.nextElementSibling.lastChild.textContent = input.value === "year" ? say.year : say.month
})))

const deal = one("[data-deal]")
if (deal) {
  const mates = all(".mate")
  const free = [[11, 13, 16.5, 17.5], [9, 11.5, 14, 16], [9, 14.5, 15.5, 17]]
  let count = 0
  deal.addEventListener("click", () => {
    // Whoever has the fewest is next.
    const mate = mates.reduce((least, other) => (other.children.length < least.children.length ? other : least))
    if (mate.children.length > 5) { mates.forEach((other) => all(".fresh", other).forEach((el) => el.remove())); return }
    const made = document.createElement("div")
    made.className = "e fresh own"
    made.innerHTML = `<b>${say.kinds[count++ % 3]}</b>${clock(free[mates.indexOf(mate)][all(".fresh", mate).length])}`
    mate.append(made)
    if (!still) { const a = deal.getBoundingClientRect(), b = made.getBoundingClientRect(); made.animate([{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px) scale(.7)`, opacity: .4 }, { transform: "none", opacity: 1 }], { duration: 750, easing: "cubic-bezier(.16, 1, .3, 1)" }) }
  })
}

const bars = one(".bars")
if (bars && !still) whileSeen(bars, () => {
  const box = bars.getBoundingClientRect(), t = clamp((innerHeight - box.top) / (innerHeight * .75))
  all(".bar", bars).forEach((bar, i) => { bar.style.transform = `translateX(${(1 - ease(part(t, i * .1, .75 + i * .1))) * (i === 1 ? 70 : -70)}%)` })
})

const tongue = one(".tongue")
addEventListener("click", ({ target }) => { if (!tongue.contains(target)) tongue.open = false })
addEventListener("keydown", ({ key }) => { if (key === "Escape") tongue.open = false })
