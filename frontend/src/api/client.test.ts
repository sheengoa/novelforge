import { describe, expect, it, vi, afterEach } from "vitest";
import {
  getCreationReadinessImpactMessages,
  getCreationReadinessMessages,
  getSessionToken,
  listChaptersWithFallback,
  mapLegacyChapter,
  resetSessionTokenForTests,
} from "./client";

describe("runtime session configuration", () => {
  it("prefers the server-injected token over stale browser storage", () => {
    resetSessionTokenForTests();
    window.localStorage.setItem("novelforge.sessionToken", "stale-token");
    (globalThis as { __NOVELFORGE_RUNTIME_CONFIG__?: { sessionToken?: string } })
      .__NOVELFORGE_RUNTIME_CONFIG__ = { sessionToken: "runtime-token" };

    expect(getSessionToken()).toBe("runtime-token");
    // SEC-05：localStorage 中遗留的旧令牌应被清除，持久化存储不保留令牌。
    expect(window.localStorage.getItem("novelforge.sessionToken")).toBeNull();

    window.localStorage.clear();
    delete (globalThis as { __NOVELFORGE_RUNTIME_CONFIG__?: unknown })
      .__NOVELFORGE_RUNTIME_CONFIG__;
    resetSessionTokenForTests();
  });

  it("migrates a leftover localStorage token into memory and clears the key", () => {
    resetSessionTokenForTests();
    window.localStorage.setItem("novelforge.sessionToken", "legacy-token");

    expect(getSessionToken()).toBe("legacy-token");
    expect(window.localStorage.getItem("novelforge.sessionToken")).toBeNull();

    window.localStorage.clear();
    resetSessionTokenForTests();
  });
});

describe("creation readiness", () => {
  it("uses the frozen database, provider, worker queue order regardless of JSON key order", () => {
    expect(
      getCreationReadinessMessages({
        checks: {
          worker_queue: { ready: false, message: "WORKER_QUEUE_URL is not configured" },
          cache: { ready: false, message: "REDIS_URL is not configured" },
          database: { ready: false, message: "DATABASE_URL is not configured" },
          object_storage: { ready: false, message: "MINIO_ENDPOINT is not configured" },
          provider: { ready: false, message: "模型服务未配置" },
        },
      }),
    ).toEqual([
      "DATABASE_URL is not configured",
      "模型服务未配置",
      "WORKER_QUEUE_URL is not configured",
    ]);
  });

  it("does not expose optional checks outside the frozen order as infrastructure warnings", () => {
    expect(
      getCreationReadinessMessages({
        checks: {
          cache: { ready: false, message: "REDIS_URL is not configured" },
          object_storage: { ready: false, message: "MINIO_ENDPOINT is not configured" },
        },
      }),
    ).toEqual([]);
  });

  it("maps failed capabilities to the frozen Agent impact order", () => {
    expect(
      getCreationReadinessImpactMessages({
        checks: {
          search: { ready: false },
          object_storage: { ready: false },
          worker_queue: { ready: false },
          provider: { ready: true },
        },
      }),
    ).toEqual([
      "后台写作任务暂不可用",
      "产物存储和导出可能受影响",
      "全文检索暂不可用",
    ]);
  });

  it("includes model generation only when the provider check fails", () => {
    expect(
      getCreationReadinessImpactMessages({
        checks: { provider: { ready: false } },
      }),
    ).toEqual(["模型生成暂不可用"]);
  });
});

describe("legacy chapter mapping", () => {
  it("maps compatibility chapter fields into the workbench contract", () => {
    expect(
      mapLegacyChapter(
        {
          id: "chapter-legacy",
          project_id: "novel-legacy",
          index: 3,
          title: "第三章",
          draft: "草稿正文",
          content: "定稿正文",
          status: "published",
          word_count: 4,
          annotations: [],
        },
        "novel-fallback",
      ),
    ).toMatchObject({
      chapter_id: "chapter-legacy",
      novel_id: "novel-legacy",
      chapter_number: 3,
      title: "第三章",
      draft: "草稿正文",
      content: "定稿正文",
      status: "published",
      word_count: 4,
    });
  });

  it("fills missing legacy fields without losing chapter content", () => {
    expect(mapLegacyChapter({ id: "chapter-minimal", index: 1, draft: "章节正文" }, "novel-1")).toEqual(
      expect.objectContaining({
        chapter_id: "chapter-minimal",
        novel_id: "novel-1",
        chapter_number: 1,
        draft: "章节正文",
        content: "章节正文",
        annotations: [],
        status: "draft",
        created_at: "1970-01-01T00:00:00Z",
        updated_at: "1970-01-01T00:00:00Z",
      }),
    );
  });

  it("rejects a legacy item without an id", () => {
    expect(() => mapLegacyChapter({ index: 1 }, "novel-1")).toThrow(
      "Legacy chapter payload is missing id",
    );
  });
});

describe("listChaptersWithFallback", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("falls back to the legacy endpoint when the v2 chapter list is empty", async () => {
    // 演示种子的实际形态：v2 列表返回空数组，legacy 兼容接口才有章节。
    const urls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        urls.push(String(input));
        if (String(input).includes("/api/novels/")) {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ chapters: [] }),
          });
        }
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              items: [{ id: "legacy-1", index: 1, title: "第一章", draft: "正文" }],
            }),
        });
      }),
    );

    const response = await listChaptersWithFallback(
      "00000000-0000-0000-0000-000000000101",
    );

    expect(response.chapters).toHaveLength(1);
    expect(response.chapters[0]).toMatchObject({
      chapter_id: "legacy-1",
      chapter_number: 1,
      title: "第一章",
    });
    expect(urls[0]).toContain("/api/novels/");
    expect(urls[1]).toContain("/api/v1/novel/v2/");
  });

  it("keeps a non-empty v2 chapter list without calling the legacy endpoint", async () => {
    const fetchMock = vi.fn((input: RequestInfo | URL) =>
      Promise.resolve({
        ok: true,
        json: () =>
          Promise.resolve({
            chapters: [
              {
                chapter_id: "v2-1",
                novel_id: "novel-1",
                chapter_number: 1,
                title: "第一章",
                draft: "",
                content: "正文",
                annotations: [],
                word_count: 2,
                status: "published",
                created_at: "2026-07-01T00:00:00Z",
                updated_at: "2026-07-01T00:00:00Z",
              },
            ],
          }),
      }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const response = await listChaptersWithFallback("00000000-0000-0000-0000-000000000202");

    expect(response.chapters).toHaveLength(1);
    expect(response.chapters[0]).toMatchObject({ chapter_id: "v2-1" });
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("surfaces the legacy error when both endpoints fail", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() =>
        Promise.resolve({
          ok: false,
          status: 503,
          statusText: "Service Unavailable",
          text: () => Promise.resolve("offline"),
        }),
      ),
    );

    await expect(
      listChaptersWithFallback("00000000-0000-0000-0000-000000000203"),
    ).rejects.toThrow("chapters");
  });
});
