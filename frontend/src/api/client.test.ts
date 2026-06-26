import { afterEach, describe, expect, it, vi } from "vitest";

import { getCurrentReview } from "./client";

describe("getCurrentReview", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("throws a clear error when the current review request fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("review service offline"),
      }),
    );

    await expect(getCurrentReview()).rejects.toThrow(
      "Failed to fetch current review: 503 Service Unavailable - review service offline",
    );
  });

  it("sends the local session token header by default", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await getCurrentReview();

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/review/current",
      expect.objectContaining({
        headers: expect.objectContaining({
          "x-novelforge-session": "local-dev-token",
        }),
      }),
    );
  });
});
