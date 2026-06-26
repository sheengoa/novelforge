import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e",
  use: {
    baseURL: "http://127.0.0.1:5173",
  },
  webServer: [
    {
      command:
        "cd .. && rm -rf .novelforge-e2e && NOVELFORGE_DATABASE_URL=sqlite:.novelforge-e2e/novelforge.sqlite NOVELFORGE_SESSION_TOKEN=local-dev-token cargo run -p novelforge-server",
      url: "http://127.0.0.1:3000/api/health",
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: "npm run dev",
      url: "http://127.0.0.1:5173",
      reuseExistingServer: !process.env.CI,
    },
  ],
});
