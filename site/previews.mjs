// Draws what people see when they share a page, and the icons: node site/previews.mjs. It needs Chrome.
import { execFileSync } from "node:child_process"
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import { pages } from "./src/pages.mjs"
import { clock, logo } from "./src/parts.mjs"
import { HEIGHT, WIDTH, headline } from "./src/preview.mjs"

const at = (path) => fileURLToPath(new URL(path, import.meta.url))
const CHROME = process.env.CHROME ?? "google-chrome"
const font = readFileSync(at("src/assets/hanken-grotesk-latin.woff2")).toString("base64")
const style = readFileSync(at("src/assets/style.css"), "utf8").replace('url("hanken-grotesk-latin.woff2")', `url("data:font/woff2;base64,${font}")`)
const icon = readFileSync(at("src/assets/icon.svg"), "utf8")
const work = mkdtempSync(join(tmpdir(), "previews-"))

const shoot = (html, width, height) => {
  const page = join(work, "page.html"), file = join(work, "page.png")
  writeFileSync(page, `<!doctype html><meta charset="utf-8">${html}`)
  execFileSync(CHROME, ["--headless=new", "--hide-scrollbars", "--force-device-scale-factor=1", "--default-background-color=00000000", `--user-data-dir=${join(work, "chrome")}`,
    `--window-size=${width},${height}`, "--virtual-time-budget=2000", `--screenshot=${file}`, `file://${page}`], { stdio: "ignore" })
  return readFileSync(file)
}

/** Events in the air, as on the stage of the start page: which, left, top, size and turns. */
const AIR = [[0, 690, 330, 1.25, 38, -24, 14], [1, 880, 60, 1.35, 34, 28, -16], [2, 1010, 300, 1.05, 44, -30, 22], [4, 640, 70, .85, 48, 26, 24], [5, 900, 470, .95, 40, 30, -12], [8, 1090, 120, .7, 50, -20, 30]]
const KINDS = ["fam", "job", "client", "job", "fam", "client", "job", "job", "fam"]
const HOURS = [15, 10, 12.5, 9, 16, 14, 9, 9, 16.5]
const air = (t) => AIR.map(([i, x, y, size, a, b, c]) => `<div class="air ${KINDS[i]}" style="left:${x}px;top:${y}px;transform:perspective(1100px) rotateX(${a}deg) rotateY(${b}deg) rotateZ(${c}deg) scale(${size})"><b>${t.events[i]}</b>${clock(HOURS[i])}</div>`).join("")

/** The part of a page that each preview shows, how large, and the page if it is another one. */
const SHOWN = { sync: [".pair", 1], family: [".pair", 1], outlook: [".pair", 1], booking: [".book", .82], calendly: [".book", .82], freelancer: [".pair", 1], consultant: [".book", .82], teams: [".crew", 1.15], prices: [".plans", .8], open: [".code", 1.5], security: [".sides", .92, "home"], processors: [".facts", .8] }

const preview = (t, all, key) => {
  const [part, size, from = key] = SHOWN[key] ?? []
  const title = headline(t, key)
  return `<style>${style}
  html, body { width: ${WIDTH}px; height: ${HEIGHT}px; overflow: hidden; background: #fff; }
  .words { position: absolute; z-index: 2; inset: 64px auto 60px 64px; width: 560px; display: flex; flex-direction: column; }
  .words .name { display: flex; align-items: center; gap: 14px; font-size: 34px; font-weight: 640; letter-spacing: -.02em; }
  .words .name svg { width: 50px; height: auto; }
  .words h1 { margin-block: auto; font-size: ${title.length > 44 ? 66 : 78}px; line-height: 1; }
  .words p { color: var(--mute); font-size: 26px; }
  .air { position: absolute; width: 210px; height: 130px; padding: 16px 18px; border-radius: 16px; background: var(--tint); color: var(--tone); font-size: 20px; line-height: 1.3; box-shadow: 0 30px 50px rgb(27 31 36 / .16); }
  .air b { display: block; font-weight: 640; }
  .piece { position: absolute; left: 680px; top: 315px; width: 900px; transform-origin: 0 50%; transform: perspective(1700px) translateY(-50%) rotateY(-17deg) rotateX(5deg) scale(${size}); }
  .piece .sides { --cut: 46%; }
  .piece .fine, .piece .term, .piece .self { display: none; }
  </style>
  <div class="words"><div class="name">${logo}Trinday</div><h1>${title}</h1><p>trinday.com</p></div>
  ${part ? `<div class="piece"></div><template>${all.find((page) => page.key === from).body}</template><script>document.querySelector(".piece").append(document.querySelector("template").content.querySelector("${part}"))</script>` : air(t)}`
}

const only = process.argv[2]
mkdirSync(at("src/assets/previews"), { recursive: true })
const made = {}
for (const file of readdirSync(at("src/texts")).sort()) {
  const lang = file.replace(".json", ""), t = JSON.parse(readFileSync(at(`src/texts/${file}`), "utf8"))
  const all = pages(t, lang)
  for (const { key } of all.filter(({ unlisted }) => !unlisted)) {
    const name = `${lang}-${key}`
    made[name] = headline(t, key)
    if (!only || name.includes(only)) writeFileSync(at(`src/assets/previews/${name}.png`), shoot(preview(t, all, key), WIDTH, HEIGHT))
  }
}
// The build compares these with the pages, so that no preview keeps an old headline.
writeFileSync(at("src/previews.json"), `${JSON.stringify(made, null, 2)}\n`)

if (!only) {
  const bare = (size, svg) => shoot(`<style>html, body { margin: 0 } svg { display: block; width: ${size}px; height: ${size}px }</style>${svg}`, size, size)
  writeFileSync(at("src/assets/icon-512.png"), bare(512, icon))
  // iOS cuts the corners itself, so its icon fills the square.
  writeFileSync(at("src/assets/apple-touch-icon.png"), bare(180, icon.replace(/<rect x="25".*?\/>/, '<rect width="512" height="512" fill="url(#tile)"/>')))
  const small = bare(48, icon.replace('viewBox="0 0 512 512"', 'viewBox="25 25 462 462"'))
  const head = Buffer.alloc(22)
  head.writeUInt16LE(1, 2); head.writeUInt16LE(1, 4); head.writeUInt8(48, 6); head.writeUInt8(48, 7); head.writeUInt16LE(1, 10); head.writeUInt16LE(32, 12); head.writeUInt32LE(small.length, 14); head.writeUInt32LE(22, 18)
  writeFileSync(at("src/assets/favicon.ico"), Buffer.concat([head, small]))
}
rmSync(work, { recursive: true, force: true })
console.log(`${Object.keys(made).length} previews`)
