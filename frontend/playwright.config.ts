import { defineConfig } from "@playwright/test";

const frontendPort = process.env.NOVELFORGE_E2E_FRONTEND_PORT ?? "4173";
const backendPort = process.env.NOVELFORGE_E2E_BACKEND_PORT ?? "3010";
const backendUrl =
  process.env.NOVELFORGE_E2E_BACKEND_URL ?? `http://127.0.0.1:${backendPort}`;
const frontendUrl = `http://127.0.0.1:${frontendPort}`;

export default defineConfig({
  testDir: "./e2e",
  workers: 1,
  use: {
    baseURL: frontendUrl,
  },
  webServer: [
    {
      command:
        `cd .. && rm -rf .novelforge-e2e && NOVELFORGE_BIND_ADDR=127.0.0.1:${backendPort} NOVELFORGE_DATABASE_URL=sqlite:.novelforge-e2e/novelforge.sqlite NOVELFORGE_SESSION_TOKEN=local-dev-token cargo run -p novelforge-server`,
      url: `${backendUrl}/api/health`,
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: `NOVELFORGE_E2E_BACKEND_URL=${backendUrl} npm run dev -- --host 127.0.0.1 --port ${frontendPort} --strictPort`,
      url: frontendUrl,
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
});
