import { defineConfig, devices } from "@playwright/test";

// UI smoke tests against the Vite frontend with the Rust side faked
// (src/dev/mockBackend.ts). The real app uses WKWebView, so CI runs WebKit;
// locally `pnpm test:ui --project=chromium` avoids a browser download.
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? "github" : "list",
  use: { baseURL: "http://localhost:1430", trace: "retain-on-failure" },
  projects: [
    { name: "webkit", use: { ...devices["Desktop Safari"], viewport: { width: 1200, height: 800 } } },
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1200, height: 800 } } },
  ],
  webServer: {
    command: "pnpm dev:mock",
    url: "http://localhost:1430",
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
  },
});
