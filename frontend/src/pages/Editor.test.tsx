import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";
import { Editor } from "./Editor";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");

  return {
    ...actual,
    cancelJob: vi.fn(),
    getSceneDraft: vi.fn(),
    recoverDraftConflict: vi.fn(),
    retryJob: vi.fn(),
    saveSceneDraft: vi.fn(),
    startWriteChapter: vi.fn(),
  };
});

import {
  cancelJob,
  getSceneDraft,
  recoverDraftConflict,
  retryJob,
  saveSceneDraft,
  startWriteChapter,
} from "../api/client";

const mockedCancelJob = vi.mocked(cancelJob);
const mockedGetSceneDraft = vi.mocked(getSceneDraft);
const mockedRecoverDraftConflict = vi.mocked(recoverDraftConflict);
const mockedRetryJob = vi.mocked(retryJob);
const mockedSaveSceneDraft = vi.mocked(saveSceneDraft);
const mockedStartWriteChapter = vi.mocked(startWriteChapter);

function resetEditorStore() {
  useEditorStore.setState(useEditorStore.getInitialState(), true);
}

function resetSessionStore() {
  useSessionStore.setState({
    currentTaskId: null,
    websocketStatus: "idle",
    acceptedSceneCount: 0,
    blockedSceneCount: 0,
    currentJobStep: null,
    riskScore: 0,
    riskAction: null,
    currentNovelId: null,
    currentNovelName: "Ember Ascendant",
    language: "zh",
  });
}

describe("Editor", () => {
  beforeEach(() => {
    resetEditorStore();
    resetSessionStore();
  });

  afterEach(() => {
    vi.useRealTimers();
    mockedCancelJob.mockReset();
    mockedGetSceneDraft.mockReset();
    mockedRecoverDraftConflict.mockReset();
    mockedRetryJob.mockReset();
    mockedSaveSceneDraft.mockReset();
    mockedStartWriteChapter.mockReset();
    resetEditorStore();
    resetSessionStore();
  });

  it("shows localized Chinese editor and drafting component demo copy by default", () => {
    render(<Editor />);

    expect(screen.getByRole("heading", { name: "编辑器" })).toBeTruthy();
    expect(screen.getAllByText("第七章：债炉").length).toBeGreaterThan(0);
    expect(screen.getAllByText("场景三").length).toBeGreaterThanOrEqual(3);
    expect(screen.getByText("已保存")).toBeTruthy();
    expect(screen.getByText("章节承诺")).toBeTruthy();
    expect(screen.getByText("读者契约")).toBeTruthy();
    expect(screen.getByText("提升烬债压力")).toBeTruthy();
    expect(screen.getByText("控制 Mei 的信息获取范围")).toBeTruthy();
    expect(screen.getAllByText("已兑现").length).toBeGreaterThan(0);
    expect(screen.getByText("有风险")).toBeTruthy();
    expect(screen.getByText("场景看板")).toBeTruthy();
    expect(screen.getByText("章节验收流水线")).toBeTruthy();
    expect(screen.getByText("4 个场景")).toBeTruthy();
    expect(screen.getByText("存在信息泄露，需重写或引用已确认的证据。")).toBeTruthy();

    expect(screen.queryByText("Chapter 7: The Debt Furnace")).toBeNull();
    expect(screen.queryByText("Scene three")).toBeNull();
    expect(screen.queryByText("Raise ember debt pressure")).toBeNull();
    expect(screen.queryByText("Waiting for scene three arbitration.")).toBeNull();
    expect(screen.queryByText("saved")).toBeNull();
  });

  it("keeps local demo draft content as authored store data", () => {
    const scene = editorScenes[2] as (typeof editorScenes)[number] & {
      draft?: string;
      draftKey?: unknown;
    };

    expect(scene.draft).toContain("梅在黄昏后走过灰桥");
    expect(scene.draftKey).toBeUndefined();
    expect(useEditorStore.getState().draft).toBe(scene.draft);
  });

  it("shows submit failure and does not create a demo job state", async () => {
    useSessionStore.setState({ currentTaskId: null, websocketStatus: "idle" });
    mockedStartWriteChapter.mockRejectedValue(new Error("provider offline"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect((await screen.findByRole("alert")).textContent).toContain(
      "无法启动章节写作任务",
    );
    expect(screen.queryByText("demo-write-chapter")).toBeNull();

    await waitFor(() => {
      expect(useSessionStore.getState().currentTaskId).toBeNull();
    });
  });

  it("shows provider timeout recovery guidance", async () => {
    mockedStartWriteChapter.mockRejectedValue(new Error("provider timeout"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect(await screen.findByText(/AI 服务响应超时/)).toBeTruthy();
  });

  it("shows non-JSON provider recovery guidance", async () => {
    mockedStartWriteChapter.mockRejectedValue(new Error("malformed JSON provider payload"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect(await screen.findByText(/模型返回了非 JSON 格式的输出/)).toBeTruthy();
  });

  it("shows job recovery controls while a job is running", async () => {
    render(<Editor />);

    expect(await screen.findByRole("button", { name: "取消任务" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "重试任务" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "重新加载场景" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "保留本地副本" })).toBeTruthy();
  });

  it("cancels the current backend job", async () => {
    useSessionStore.setState({ currentTaskId: "queue-job-1" });
    mockedCancelJob.mockResolvedValue({
      queue_job_id: "queue-job-1",
      status: "cancelled",
      progress_step: "cancelled",
      progress_percent: 0,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "取消任务" }));

    await waitFor(() => {
      expect(mockedCancelJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("任务 已取消")).toBeTruthy();
    expect(useSessionStore.getState().currentJobStep).toBe("cancelled");
  });

  it("retries the current backend job", async () => {
    useSessionStore.setState({ currentTaskId: "queue-job-1" });
    mockedRetryJob.mockResolvedValue({
      queue_job_id: "queue-job-1",
      status: "retry_queued",
      progress_step: "retry_queued",
      progress_percent: 0,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "重试任务" }));

    await waitFor(() => {
      expect(mockedRetryJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("任务 等待重试")).toBeTruthy();
    expect(useSessionStore.getState().currentJobStep).toBe("retry_queued");
  });

  it("submits the current editor draft to the backend", async () => {
    mockedStartWriteChapter.mockResolvedValue({
      job_id: "00000000-0000-0000-0000-000000000999",
      accepted_scene_count: 1,
      blocked_scene_count: 0,
    });

    render(<Editor />);

    const draft = screen.getByLabelText("场景草稿");
    fireEvent.change(draft, { target: { value: "Lin Chen hides the ember clue." } });
    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    await waitFor(() => {
      expect(mockedStartWriteChapter).toHaveBeenCalledWith({
        idempotency_key: expect.any(String),
        scene_drafts: [
          {
            scene_id: "00000000-0000-0000-0000-000000000113",
            text: "Lin Chen hides the ember clue.",
          },
        ],
      });
    });
  });

  it("autosaves dirty drafts with the current base revision", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 2,
      draft_text: "revised scene",
    });

    render(<Editor />);

    await Promise.resolve();
    expect(mockedGetSceneDraft).toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("场景草稿"), {
      target: { value: "revised scene" },
    });
    await vi.advanceTimersByTimeAsync(900);
    await Promise.resolve();

    expect(mockedSaveSceneDraft).toHaveBeenCalledWith(
      "00000000-0000-0000-0000-000000000201",
      "00000000-0000-0000-0000-000000000113",
      {
        base_revision: 1,
        draft_text: "revised scene",
      },
    );
  });

  it("shows autosave errors in the latest selected language", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      language: "en",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockRejectedValue(new Error("storage offline"));

    render(<Editor />);

    await Promise.resolve();
    fireEvent.change(screen.getByLabelText("Scene draft"), {
      target: { value: "draft with autosave failure" },
    });
    useSessionStore.getState().setLanguage("zh");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(900);
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByText("无法自动保存草稿。")).toBeTruthy();
    expect(screen.queryByText("Unable to autosave draft.")).toBeNull();
  });

  it("shows draft conflict recovery actions", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockRejectedValue(new Error("409 Conflict"));
    mockedRecoverDraftConflict.mockResolvedValue({
      action: "draft-conflict",
      status: "needs_user_action",
      message: "Reload scene or keep local copy before saving again.",
    });

    render(<Editor />);

    await act(async () => {
      await Promise.resolve();
      fireEvent.change(screen.getByLabelText("场景草稿"), {
        target: { value: "conflicting scene" },
      });
      await vi.advanceTimersByTimeAsync(900);
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByRole("button", { name: "重新加载场景" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "保留本地副本" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "保留本地副本" }));

    await waitFor(() => {
      expect(mockedRecoverDraftConflict).toHaveBeenCalled();
    });
    expect(await screen.findByText("Reload scene or keep local copy before saving again.")).toBeTruthy();
  });
});
