import fs from "node:fs";
import path from "node:path";

import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

const backendUrl =
  (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env
    ?.NOVELFORGE_E2E_BACKEND_URL ?? "http://127.0.0.1:3000";

const frozenImageResponseHeaders = {
  "content-disposition": 'attachment; filename="sheengo.webp"',
  "content-security-policy": "script-src 'none'; frame-src 'none'; sandbox;",
  vary: "Accept",
};

function serveFrozenImage(request: import("node:http").IncomingMessage, response: import("node:http").ServerResponse, next: () => void) {
  if (!request.url?.startsWith("/_next/image?")) {
    next();
    return;
  }

  const width = new URL(request.url, "http://novelforge.local").searchParams.get("w");
  const filename = width === "96" ? "sheengo-96.webp" : width === "48" ? "sheengo-48.webp" : null;
  if (!filename) {
    next();
    return;
  }

  const imagePath = path.resolve("public", filename);
  if (!fs.existsSync(imagePath)) {
    next();
    return;
  }

  for (const [name, value] of Object.entries(frozenImageResponseHeaders)) {
    response.setHeader(name, value);
  }
  response.setHeader("content-type", "image/webp");
  response.end(fs.readFileSync(imagePath));
}

export default defineConfig({
  plugins: [
    react(),
    {
      name: "novelforge-frozen-image-headers",
      configureServer(server) {
        server.middlewares.use((request, response, next) => {
          if (request.url?.startsWith("/_next/image?")) {
            serveFrozenImage(request, response, next);
            return;
          }
          if (request.url === "/sheengo.png") {
            for (const [name, value] of Object.entries(frozenImageResponseHeaders)) {
              response.setHeader(name, value);
            }
          }
          next();
        });
      },
      configurePreviewServer(server) {
        server.middlewares.use(serveFrozenImage);
      },
    },
  ],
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
