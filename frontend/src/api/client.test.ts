import { afterEach, describe, expect, it, vi } from "vitest";

import { getCurrentReview, startWriteChapter } from "./client";

describe("api client", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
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

  it("posts submitted scene drafts when starting chapter writing", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        job_id: "job-1",
        accepted_scene_count: 1,
        blocked_scene_count: 0,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await startWriteChapter({
      scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/write-chapter", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
      }),
    });
  });

  it("keeps chapter writing requests bodyless when no draft is submitted", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        job_id: "job-1",
        accepted_scene_count: 2,
        blocked_scene_count: 1,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await startWriteChapter();

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/write-chapter", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(init.headers).not.toHaveProperty("Content-Type");
    expect(init).not.toHaveProperty("body");
  });
});
