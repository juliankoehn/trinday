import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vitest/config"

export default defineConfig({
  root: `${import.meta.dirname}/ui`,
  base: "./",
  plugins: [react(), tailwindcss()],
  build: { outDir: "../dist", emptyOutDir: true, target: "safari18" },
  test: { environment: "jsdom", setupFiles: ["./test-setup.ts"], css: false },
})
