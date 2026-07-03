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
        theme: "light",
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
      theme: "light",
    });
  });

  it("persists the independent world bible page", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().setCurrentPage("world-bible");

    const persisted = JSON.parse(localStorage.getItem(SESSION_STORAGE_KEY) ?? "{}");

    expect(useSessionStore.getState().currentPage).toBe("world-bible");
    expect(persisted.currentPage).toBe("world-bible");

    const reloaded = await importSessionStore();
    expect(reloaded.useSessionStore.getState().currentPage).toBe("world-bible");
  });

  it("opens character change detail without persisting intervention context", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().openCharacterChangeDetail({
      interventionId: "intervention-1",
      description: "审阅人物库更新建议：{}",
    });

    const persisted = JSON.parse(localStorage.getItem(SESSION_STORAGE_KEY) ?? "{}");

    expect(useSessionStore.getState().currentPage).toBe("character-change-detail");
    expect(useSessionStore.getState().characterChangeDetailContext).toEqual({
      interventionId: "intervention-1",
      description: "审阅人物库更新建议：{}",
    });
    expect(persisted.currentPage).toBe("character-change-detail");
    expect(persisted.characterChangeDetailContext).toBeUndefined();
  });

  it("opens master outline branch detail without persisting branch context", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().openMasterOutlineBranchDetail({
      id: "branch-1",
      label: "主角黑化线",
      status: "Active",
      parent_label: "九霄之巅",
      diff_summary: "第二卷改为主角主动复仇",
      conflict_count: 2,
      diff_items: [
        {
          kind: "outline_title",
          label: "总纲标题",
          before: "九霄之巅",
          after: "九霄之巅：黑化线",
        },
      ],
    });

    const persisted = JSON.parse(localStorage.getItem(SESSION_STORAGE_KEY) ?? "{}");

    expect(useSessionStore.getState().currentPage).toBe("master-outline-branch-detail");
    expect(useSessionStore.getState().masterOutlineBranchDetailContext?.label).toBe("主角黑化线");
    expect(persisted.currentPage).toBe("master-outline-branch-detail");
    expect(persisted.masterOutlineBranchDetailContext).toBeUndefined();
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

  it("marks live generation as interrupted with the retained generated text", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().interruptLiveGeneration("job-1", "引用修改触发返修", 4);

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
    expect(useSessionStore.getState().liveGenerationInterruption).toEqual({
      reason: "引用修改触发返修",
      position: 4,
    });
  });

  it("ignores additional live tokens after generation is interrupted", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().interruptLiveGeneration("job-1", "user_quote_revise", 4);
    useSessionStore.getState().appendLiveGeneratedText("job-1", 2, "后续不应显示");

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
  });

  it("ignores completion events after generation is interrupted", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().interruptLiveGeneration("job-1", "user_quote_revise", 4);
    useSessionStore.getState().completeLiveGeneration("job-1", "完整正文不应覆盖");

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
  });

  it("ignores failure events after generation is interrupted", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().interruptLiveGeneration("job-1", "user_quote_revise", 4);
    useSessionStore.getState().failLiveGeneration("job-1", "provider cancelled late");

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
    expect(useSessionStore.getState().liveGenerationError).toBeNull();
  });

  it("ignores additional live tokens after generation is completed", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().completeLiveGeneration("job-1", "夜色如墨");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 2, "迟到片段");

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("completed");
  });

  it("keeps completed status when a failure event arrives late", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().completeLiveGeneration("job-1", "夜色如墨");
    useSessionStore.getState().failLiveGeneration("job-1", "provider failed late");

    expect(useSessionStore.getState().liveGenerationStatus).toBe("completed");
    expect(useSessionStore.getState().liveGenerationError).toBeNull();
  });

  it("keeps failed status when a completion event arrives late", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().resetLiveGeneration("job-1");
    useSessionStore.getState().appendLiveGeneratedText("job-1", 1, "夜色如墨");
    useSessionStore.getState().failLiveGeneration("job-1", "provider failed");
    useSessionStore.getState().completeLiveGeneration("job-1", "完整正文不应覆盖");

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("failed");
    expect(useSessionStore.getState().liveGenerationError).toBe("provider failed");
  });

  it("records the completed live generation operation", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().completeLiveGeneration("job-1", "润色后的正文", "polish");

    expect(useSessionStore.getState().liveGenerationStatus).toBe("completed");
    expect(useSessionStore.getState().liveGenerationOperation).toBe("polish");
    expect(useSessionStore.getState().liveGeneratedText).toBe("润色后的正文");
  });

  it("records realtime stream annotations by id", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().recordStreamAnnotation({
      id: "ann-1",
      start: 0,
      end: 4,
      severity: "important",
      agent: "Auditor",
      message: "战斗描写与前文不一致",
      suggestion: "改为金丹期",
    });
    useSessionStore.getState().recordStreamAnnotation({
      id: "ann-1",
      start: 0,
      end: 4,
      severity: "fatal",
      agent: "Continuity",
      message: "人物关系矛盾",
    });

    expect(useSessionStore.getState().streamAnnotations).toEqual([
      {
        id: "ann-1",
        start: 0,
        end: 4,
        severity: "fatal",
        agent: "Continuity",
        message: "人物关系矛盾",
      },
    ]);
  });

  it("records and updates realtime revision hunks by id", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().recordRevisionHunk({
      chapterId: "chapter-1",
      hunkId: "hunk-1",
      before: "自己还有退路",
      after: "自己已经没有退路",
      status: "created",
      action: null,
    });
    useSessionStore.getState().recordRevisionHunk({
      chapterId: "chapter-1",
      hunkId: "hunk-1",
      before: "自己还有退路",
      after: "自己真的没有退路",
      status: "created",
      action: null,
    });

    expect(useSessionStore.getState().revisionHunks).toEqual([
      {
        chapterId: "chapter-1",
        hunkId: "hunk-1",
        before: "自己还有退路",
        after: "自己真的没有退路",
        status: "created",
        action: null,
      },
    ]);
  });

  it("stores realtime agent statuses", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().setAgentStatuses([
      { kind: "Director", status: "working" },
      { kind: "Writer", status: "waiting" },
    ]);

    expect(useSessionStore.getState().agentStatuses).toEqual([
      { kind: "Director", status: "working" },
      { kind: "Writer", status: "waiting" },
    ]);
  });

  it("sends V2 frames through the active job socket sender", async () => {
    const { useSessionStore } = await importSessionStore();
    const sendFrame = vi.fn().mockReturnValue(true);

    useSessionStore.getState().setV2FrameSender(sendFrame);

    expect(
      useSessionStore.getState().sendV2Frame({
        type: "chat.message",
        id: "msg-1",
        text: "这句措辞更克制一点",
        quote: {
          chapter_id: "chapter-1",
          start_char: 8,
          end_char: 18,
          text: "夜风像刀一样刮过山脊。",
        },
        command: "/revise",
        timestamp: "2026-07-01T12:01:00Z",
      }),
    ).toBe(true);

    expect(sendFrame).toHaveBeenCalledWith({
      type: "chat.message",
      id: "msg-1",
      text: "这句措辞更克制一点",
      quote: {
        chapter_id: "chapter-1",
        start_char: 8,
        end_char: 18,
        text: "夜风像刀一样刮过山脊。",
      },
      command: "/revise",
      timestamp: "2026-07-01T12:01:00Z",
    });
  });

  it("pushes and dismisses global toast notifications", async () => {
    const { useSessionStore } = await importSessionStore();

    useSessionStore.getState().pushToast({
      tone: "success",
      message: "配置已保存。",
    });

    const [toast] = useSessionStore.getState().toasts;
    expect(toast).toMatchObject({
      tone: "success",
      message: "配置已保存。",
    });
    expect(toast.id).toBeTruthy();

    useSessionStore.getState().dismissToast(toast.id);

    expect(useSessionStore.getState().toasts).toEqual([]);
  });
});
