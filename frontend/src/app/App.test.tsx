import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { App } from "./App";

vi.mock("../api/websocket", () => ({
  connectJobEvents: vi.fn(() => vi.fn()),
}));

import { connectJobEvents } from "../api/websocket";

const mockedConnectJobEvents = vi.mocked(connectJobEvents);

describe("App job stream", () => {
  afterEach(() => {
    mockedConnectJobEvents.mockClear();
    vi.unstubAllGlobals();
    useSessionStore.setState({
      currentPage: "dashboard",
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
      currentTaskId: null,
      websocketStatus: "idle",
      currentJobStep: null,
      riskScore: 0,
      riskAction: null,
      language: "zh",
    });
  });

  it("connects job events when a current task id exists", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalledWith(
        "job-123",
        expect.any(Function),
        expect.objectContaining({
          onOpen: expect.any(Function),
          onClose: expect.any(Function),
          onError: expect.any(Function),
        }),
      );
    });
  });

  it("appends provider text delta events to session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    onEvent({
      kind: "provider_text_delta",
      job_id: "job-123",
      operation: "draft_chapter",
      sequence: 1,
      delta: "正文",
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("正文");
  });

  it("shows a new novel entry when no novels are loaded", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/novels") {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ novels: [] }),
          });
        }

        return Promise.resolve({
          ok: false,
          status: 404,
          statusText: "Not Found",
          text: () => Promise.resolve("missing"),
        });
      }),
    );

    render(<App />);

    expect(await screen.findByRole("button", { name: "新建小说" })).toBeTruthy();
  });
});
