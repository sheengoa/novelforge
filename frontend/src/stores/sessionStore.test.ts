import { afterEach, describe, expect, it } from "vitest";

import { SESSION_STORAGE_KEY, useSessionStore } from "./sessionStore";

describe("sessionStore persistence", () => {
  afterEach(() => {
    localStorage.clear();
    useSessionStore.setState({
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
      currentPage: "dashboard",
      currentTaskId: null,
      websocketStatus: "idle",
      acceptedSceneCount: 0,
      blockedSceneCount: 0,
      currentJobStep: null,
      riskScore: 0,
      riskAction: null,
      language: "en",
    });
  });

  it("persists selected novel, current page, and language without persisting job state", () => {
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
});
