/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // The app's content policy only loads its own files: a small font inlined as data: would be blocked.
  build: { assetsInlineLimit: 0 },
  server: { port: 1420, strictPort: true },
  test: { environment: "jsdom", globals: true },
});
