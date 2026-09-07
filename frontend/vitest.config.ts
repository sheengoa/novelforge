import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// ENG-05：独立的 vitest 配置。存在本文件时 vitest 优先于 vite.config.ts，
// 因此把 vite.config.ts 的既有 test 配置（jsdom 环境、globals）原样迁入，
// 并补充 v8 coverage；dev 服务器与 /api 代理仍由 vite.config.ts 提供。
export default defineConfig({
  plugins: [react()],
  test: {
    environment: "jsdom",
    globals: true,
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/**/*.test.*", "src/contracts/generated/**"],
    },
  },
});
