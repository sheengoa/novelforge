import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

const backendUrl =
  (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env
    ?.NOVELFORGE_E2E_BACKEND_URL ?? "http://127.0.0.1:3000";

export default defineConfig({
  plugins: [react()],
  server: {
    host: "127.0.0.1",
    port: 5173,
    proxy: {
      "/api": {
        target: backendUrl,
        changeOrigin: true,
        ws: true,
      },
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
  },
});
