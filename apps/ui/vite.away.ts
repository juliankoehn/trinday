import { defineConfig } from "vite"

/** The page for the moment in which the server restarts. Browsers want it as one file whose name stays. It comes after the usual build, into the same folder. */
export default defineConfig({
  root: import.meta.dirname,
  build: {
    target: "safari18", emptyOutDir: false, copyPublicDir: false,
    rolldownOptions: { input: `${import.meta.dirname}/src/away.ts`, output: { format: "iife", entryFileNames: "away.js" } },
  },
})
