import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";
import { Editor } from "./Editor";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");

  return {
    ...actual,
    startWriteChapter: vi.fn(),
  };
});

import { startWriteChapter } from "../api/client";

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
});
