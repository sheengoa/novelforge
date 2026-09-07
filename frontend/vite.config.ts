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
  build: {
    rollupOptions: {
      output: {
        // PERF-11：vendor 预分组，与业务页面 chunk（React.lazy 按页分割）解耦，
        // 页面迭代时 vendor chunk 哈希保持稳定，利于浏览器长缓存。
        // Vite 8（Rolldown）仅支持函数形式的 manualChunks。
        manualChunks(id: string) {
          if (!id.includes("node_modules")) {
            return undefined;
          }
          if (id.includes("lucide-react")) {
            return "vendor-icons";
          }
          if (id.includes("zustand") || id.includes("@tanstack")) {
            return "vendor-state";
          }
          return "vendor-react";
        },
      },
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
  },
});
