import { defineConfig } from "@playwright/test";

const frontendPort = process.env.NOVELFORGE_E2E_FRONTEND_PORT ?? "4173";
const backendUrl = process.env.NOVELFORGE_E2E_BACKEND_URL ?? "http://127.0.0.1:3000";
const frontendUrl = `http://127.0.0.1:${frontendPort}`;

export default defineConfig({
  testDir: "./e2e",
  use: {
    baseURL: frontendUrl,
  },
  webServer: [
    {
      command:
        "cd .. && rm -rf .novelforge-e2e && NOVELFORGE_DATABASE_URL=sqlite:.novelforge-e2e/novelforge.sqlite NOVELFORGE_SESSION_TOKEN=local-dev-token cargo run -p novelforge-server",
      url: `${backendUrl}/api/health`,
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: `npm run dev -- --host 127.0.0.1 --port ${frontendPort} --strictPort`,
      url: frontendUrl,
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
});
