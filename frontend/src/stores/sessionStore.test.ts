import { afterEach, describe, expect, it, vi } from "vitest";

const SESSION_STORAGE_KEY = "novelforge.session.v1";

async function importSessionStore() {
  vi.resetModules();
  return await import("./sessionStore");
}

describe("sessionStore persistence", () => {
  afterEach(() => {
    localStorage.clear();
    vi.resetModules();
  });

  it("starts fresh sessions in Chinese when no preference is persisted", async () => {
    const { useSessionStore } = await importSessionStore();

    expect(useSessionStore.getState().language).toBe("zh");
  });

  it("preserves an explicitly persisted English preference", async () => {
    localStorage.setItem(
      SESSION_STORAGE_KEY,
      JSON.stringify({
        version: 1,
        currentNovelId: null,
        currentNovelName: "Ember Ascendant",
        currentPage: "dashboard",
        language: "en",
      }),
    );

    const { useSessionStore } = await importSessionStore();

    expect(useSessionStore.getState().language).toBe("en");
  });

  it("persists selected novel, current page, and language without persisting job state", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().setCurrentNovel("novel-1", "Ash Crown");
    useSessionStore.getState().setCurrentPage("editor");
    useSessionStore.getState().setLanguage("zh");
    useSessionStore.getState().setCurrentTaskId("job-should-not-persist");

    const persisted = JSON.parse(localStorage.getItem(SESSION_STORAGE_KEY) ?? "{}");

    expect(persisted).toEqual({
      version: 1,
      currentNovelId: "novel-1",
      currentNovelName: "Ash Crown",
      currentPage: "editor",
      language: "zh",
    });
  });

  it("appends live generated text by increasing sequence", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "甲");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "重复");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 2, "乙");

    expect(useSessionStore.getState().liveGeneratedText).toBe("甲乙");
    expect(useSessionStore.getState().liveGenerationSequence).toBe(2);
  });
});
