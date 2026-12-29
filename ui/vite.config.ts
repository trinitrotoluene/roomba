import { resolve } from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const ui = import.meta.dirname;

export default defineConfig({
  root: ui,
  appType: "mpa",
  plugins: [react()],
  clearScreen: false,
  // The address `devUrl` in src-tauri/tauri.conf.json names.
  server: { port: 1420, strictPort: true },
  build: {
    outDir: "dist",
    // The CSP allows neither data: addresses nor inline scripts.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    rolldownOptions: {
      // gallery.html is for development only and stays out.
      input: ["overlay.html", "lookup.html", "settings.html"].map((page) => resolve(ui, page)),
    },
  },
});
