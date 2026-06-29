import { afterEach, describe, expect, it, vi } from "vitest";

import {
  confirmQualityReport,
  createNovel,
  exportNovel,
  getCurrentReview,
  getDiagnostics,
  getOperations,
  getQualityReport,
  listNovels,
  recoverDraftConflict,
  recoverProviderConfig,
  startGeneratePreview,
  startWriteChapter,
} from "./client";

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

  it("fetches the current quality report", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        final_verdict: "blocked",
        fatal_count: 1,
        important_count: 0,
        suggestion_count: 0,
        human_confirmation_required: true,
        false_positive_state: "unreviewed",
        human_confirmation_state: "required",
        explanations: [
          {
            severity: "fatal",
            category: "hidden_knowledge",
            evidence_quote: "hidden ember secret",
            suggested_action: "Rewrite as suspicion.",
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getQualityReport()).resolves.toMatchObject({
      final_verdict: "blocked",
      fatal_count: 1,
      human_confirmation_required: true,
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/quality-report/current", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts quality confirmation actions", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        false_positive_state: "marked_false_positive",
        human_confirmation_state: "confirmed",
        message: "Finding marked as false positive after human review.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(confirmQualityReport(null, "mark_false_positive")).resolves.toMatchObject({
      false_positive_state: "marked_false_positive",
      human_confirmation_state: "confirmed",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/quality-report/confirmation", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({ action: "mark_false_positive" }),
    });
  });

  it("starts provider generation previews", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({ job_id: "job-preview-1" }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      startGeneratePreview({ prompt: "写一章。", operation: "draft_chapter", novel_id: "novel-1" }),
    ).resolves.toEqual({ job_id: "job-preview-1" });

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/generate-preview", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        prompt: "写一章。",
        operation: "draft_chapter",
        novel_id: "novel-1",
      }),
    });
  });

  it("posts provider recovery checks", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        action: "provider-config",
        status: "needs_user_action",
        message: "Set environment variable NOVELFORGE_TEST_KEY and retry provider health check.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(recoverProviderConfig()).resolves.toMatchObject({
      action: "provider-config",
      status: "needs_user_action",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/recovery/provider-config", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts draft conflict recovery checks", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        action: "draft-conflict",
        status: "needs_user_action",
        message: "Reload scene or keep local copy before saving again.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(recoverDraftConflict()).resolves.toMatchObject({
      action: "draft-conflict",
      status: "needs_user_action",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/recovery/draft-conflict", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("exports novels as txt when requested", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      text: vi.fn().mockResolvedValue("第 1 章 破晓\n正文"),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(exportNovel("novel-1", "txt")).resolves.toBe("第 1 章 破晓\n正文");

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/export?format=txt", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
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

  it("lists novels from the novels endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({ novels: [] }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(listNovels()).resolves.toEqual({ novels: [] });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels", {
      method: "GET",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("creates a novel through the novels endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "Ash Crown",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await createNovel({
      title: "Ash Crown",
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        title: "Ash Crown",
        target_reader: "Progression readers",
        long_term_promise: "A fallen heir rebuilds a flame empire.",
      }),
    });
  });

  it("loads diagnostics from the diagnostics endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        total_llm_calls: 2,
        total_tokens: 40,
        average_latency_ms: 200,
        error_count: 1,
        blocked_call_count: 1,
        human_intervention_count: 1,
        blocker_rate_percent: 25,
        human_intervention_rate_percent: 25,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getDiagnostics()).resolves.toEqual({
      total_llm_calls: 2,
      total_tokens: 40,
      average_latency_ms: 200,
      error_count: 1,
      blocked_call_count: 1,
      human_intervention_count: 1,
      blocker_rate_percent: 25,
      human_intervention_rate_percent: 25,
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/diagnostics", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("loads operations from the operations endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        operations: [
          {
            operation_kind: "backup",
            status: "ok",
            message: "backup created",
            created_at: "123",
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getOperations()).resolves.toEqual({
      operations: [
        {
          operation_kind: "backup",
          status: "ok",
          message: "backup created",
          created_at: "123",
        },
      ],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/operations", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("exports a novel through the novel export endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "Ash Crown",
        chapters: [],
        audit_records: [],
        plotlines: [],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await exportNovel("00000000-0000-0000-0000-000000000201");

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/00000000-0000-0000-0000-000000000201/export?format=json",
      {
        headers: expect.objectContaining({
          Accept: "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
      },
    );
  });
});
