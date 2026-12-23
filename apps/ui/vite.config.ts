import { existsSync, readFileSync } from "node:fs"
import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vitest/config"

// Development in a browser goes through this proxy, so the token never reaches the page.
const secrets = `${import.meta.dirname}/../../dev.local`
const token = existsSync(secrets) ? readFileSync(secrets, "utf8").match(/^CALENDAR_DEV_TOKEN=(.+)$/m)?.[1] : undefined

export default defineConfig({
  root: import.meta.dirname,
  base: "./",
  plugins: [react(), tailwindcss()],
  build: { target: "safari18", assetsInlineLimit: 0 },
  server: {
    port: 4871,
    strictPort: true,
    proxy: { "/api": { target: `http://127.0.0.1:${process.env.CALENDAR_PORT ?? 4870}`, headers: { authorization: `Bearer ${token}` } } },
  },
  test: { environment: "jsdom", setupFiles: ["./test/setup.ts"], css: false, env: { TZ: "Europe/Berlin" } },
})
