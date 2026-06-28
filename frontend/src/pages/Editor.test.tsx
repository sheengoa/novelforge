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
  const initialScene = editorScenes[2];

  useEditorStore.setState({
    currentChapter: "Chapter 7: The Debt Furnace",
    currentSceneId: initialScene.id,
    currentScene: initialScene.title,
    draft: initialScene.draft,
    sceneDrafts: Object.fromEntries(editorScenes.map((scene) => [scene.id, scene.draft])),
    saveState: "saved",
  });
}

describe("Editor", () => {
  beforeEach(() => {
    resetEditorStore();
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
    });
  });

  it("shows submit failure and does not create a demo job state", async () => {
    useSessionStore.setState({ currentTaskId: null, websocketStatus: "idle" });
    mockedStartWriteChapter.mockRejectedValue(new Error("provider offline"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "Submit chapter" }));

    expect((await screen.findByRole("alert")).textContent).toContain(
      "Unable to start chapter writing job",
    );
    expect(screen.queryByText("demo-write-chapter")).toBeNull();

    await waitFor(() => {
      expect(useSessionStore.getState().currentTaskId).toBeNull();
    });
  });

  it("shows provider timeout recovery guidance", async () => {
    mockedStartWriteChapter.mockRejectedValue(new Error("provider timeout"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "Submit chapter" }));

    expect(await screen.findByText(/Provider timed out/)).toBeTruthy();
  });

  it("shows non-JSON provider recovery guidance", async () => {
    mockedStartWriteChapter.mockRejectedValue(new Error("malformed JSON provider payload"));

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "Submit chapter" }));

    expect(await screen.findByText(/Model returned non-JSON output/)).toBeTruthy();
  });

  it("shows job recovery controls while a job is running", async () => {
    render(<Editor />);

    expect(await screen.findByRole("button", { name: "Cancel job" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry job" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Reload scene" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Keep local copy" })).toBeTruthy();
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

    fireEvent.click(screen.getByRole("button", { name: "Cancel job" }));

    await waitFor(() => {
      expect(mockedCancelJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("Job cancelled")).toBeTruthy();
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

    fireEvent.click(screen.getByRole("button", { name: "Retry job" }));

    await waitFor(() => {
      expect(mockedRetryJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("Job retry_queued")).toBeTruthy();
    expect(useSessionStore.getState().currentJobStep).toBe("retry_queued");
  });

  it("submits the current editor draft to the backend", async () => {
    mockedStartWriteChapter.mockResolvedValue({
      job_id: "00000000-0000-0000-0000-000000000999",
      accepted_scene_count: 1,
      blocked_scene_count: 0,
    });

    render(<Editor />);

    const draft = screen.getByLabelText("Scene draft");
    fireEvent.change(draft, { target: { value: "Lin Chen hides the ember clue." } });
    fireEvent.click(screen.getByRole("button", { name: "Submit chapter" }));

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

    fireEvent.change(screen.getByLabelText("Scene draft"), {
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
      fireEvent.change(screen.getByLabelText("Scene draft"), {
        target: { value: "conflicting scene" },
      });
      await vi.advanceTimersByTimeAsync(900);
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByRole("button", { name: "Reload scene" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Keep local copy" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Keep local copy" }));

    await waitFor(() => {
      expect(mockedRecoverDraftConflict).toHaveBeenCalled();
    });
    expect(await screen.findByText("Reload scene or keep local copy before saving again.")).toBeTruthy();
  });
});
