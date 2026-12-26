import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite"

/** The booking page as a part of other websites. It comes after the usual build, into the same folder. */
export default defineConfig({
  root: import.meta.dirname,
  // The files find each other by where they are, not by where the website is.
  base: "./",
  plugins: [react(), tailwindcss()],
  build: {
    target: "safari18", assetsInlineLimit: 0, emptyOutDir: false, copyPublicDir: false, modulePreload: { polyfill: false },
    rolldownOptions: {
      input: { embed: `${import.meta.dirname}/src/embed/element.ts` },
      // The first name is in the websites of others and must stay.
      output: {
        entryFileNames: "[name].js", chunkFileNames: "assets/embed-[name]-[hash].js", assetFileNames: "assets/[name]-[hash][extname]",
        // It changes less often than the rest, so browsers can keep it.
        codeSplitting: { groups: [{ name: "react", test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/ }] },
      },
    },
  },
})
