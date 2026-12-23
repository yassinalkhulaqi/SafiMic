import { defineConfig } from "@playwright/test";

// The UI is a static page; the tests mock the Tauri bridge, so a plain file
// server is enough. `npm test` in this directory runs them.
export default defineConfig({
  testMatch: "ui.test.mjs",
  fullyParallel: false,
  workers: 1,
  reporter: [["list"]],
  use: {
    baseURL: "http://127.0.0.1:8765",
    viewport: { width: 1100, height: 900 },
  },
  webServer: {
    command: "python3 -m http.server 8765 --bind 127.0.0.1 --directory ../ui",
    url: "http://127.0.0.1:8765/index.html",
    reuseExistingServer: true,
  },
});
