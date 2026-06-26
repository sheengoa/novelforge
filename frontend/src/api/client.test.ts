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
});
