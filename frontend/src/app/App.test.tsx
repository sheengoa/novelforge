import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { App } from "./App";

vi.mock("../api/websocket", () => ({
  connectJobEvents: vi.fn(() => ({
    disconnect: vi.fn(),
    sendFrame: vi.fn(),
  })),
}));

vi.mock("../pages/Dashboard", () => ({
  Dashboard: () => {
    if (useSessionStore.getState().currentNovelName === "__throw_dashboard__") {
      throw new Error("dashboard exploded");
    }

    return <div>Dashboard page</div>;
  },
}));

import { connectJobEvents } from "../api/websocket";

const mockedConnectJobEvents = vi.mocked(connectJobEvents);

describe("App job stream", () => {
  afterEach(() => {
    mockedConnectJobEvents.mockClear();
    vi.unstubAllGlobals();
    useSessionStore.setState({
      currentPage: "dashboard",
      characterChangeDetailContext: null,
      masterOutlineBranchDetailContext: null,
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
      currentTaskId: null,
      websocketStatus: "idle",
      currentJobStep: null,
      liveGenerationJobId: null,
      liveGenerationOperation: null,
      liveGeneratedText: "",
      liveGenerationSequence: 0,
      liveGenerationStatus: "idle",
      liveGenerationError: null,
      liveGenerationInterruption: null,
      streamAnnotations: [],
      riskScore: 0,
      riskAction: null,
      language: "zh",
      theme: "light",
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
          // BIZ-11：连接回调契约由 onOpen/onClose/onError 改为统一的 onStatus 状态机。
          onStatus: expect.any(Function),
        }),
      );
    });
  });

  it("registers the active job socket sender for V2 frames", async () => {
    const sendFrame = vi.fn().mockReturnValue(true);
    const disconnect = vi.fn();
    mockedConnectJobEvents.mockReturnValueOnce({ disconnect, sendFrame });
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    const { unmount } = render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    expect(
      useSessionStore.getState().sendV2Frame({
        type: "chat.message",
        id: "msg-1",
        text: "这句措辞更克制一点",
        quote: null,
        command: "/revise",
        timestamp: "2026-07-01T12:01:00Z",
      }),
    ).toBe(true);
    expect(sendFrame).toHaveBeenCalledWith({
      type: "chat.message",
      id: "msg-1",
      text: "这句措辞更克制一点",
      quote: null,
      command: "/revise",
      timestamp: "2026-07-01T12:01:00Z",
    });

    unmount();

    expect(disconnect).toHaveBeenCalledTimes(1);
    expect(
      useSessionStore.getState().sendV2Frame({
        type: "chat.message",
        id: "msg-2",
        text: "离线消息",
        quote: null,
        command: null,
        timestamp: "2026-07-01T12:02:00Z",
      }),
    ).toBe(false);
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

  it("records V2 stream interruption frames in session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.interrupted",
        chapter_id: "chapter-1",
        reason: "引用修改触发返修",
        position: 12,
      });
    });

    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
    expect(useSessionStore.getState().liveGenerationInterruption).toEqual({
      reason: "引用修改触发返修",
      position: 12,
    });
  });

  it("appends V2 stream token frames to live generation state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "夜色如墨",
        position: 1,
      });
      onEvent({
        type: "stream.complete",
        chapter_id: "chapter-1",
        word_count: 4,
      });
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("completed");
  });

  it("ignores V2 stream token frames after completion", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "夜色如墨",
        position: 1,
      });
      onEvent({
        type: "stream.complete",
        chapter_id: "chapter-1",
        word_count: 4,
      });
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "迟到片段",
        position: 2,
      });
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("completed");
  });

  it("stops appending V2 stream token frames after interruption", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "夜色如墨",
        position: 1,
      });
      onEvent({
        type: "stream.interrupted",
        chapter_id: "chapter-1",
        reason: "user_quote_revise",
        position: 4,
      });
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "后续不应显示",
        position: 2,
      });
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
  });

  it("ignores V2 stream complete frames after interruption", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "夜色如墨",
        position: 1,
      });
      onEvent({
        type: "stream.interrupted",
        chapter_id: "chapter-1",
        reason: "user_quote_revise",
        position: 4,
      });
      onEvent({
        type: "stream.complete",
        chapter_id: "chapter-1",
        word_count: 12,
      });
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
  });

  it("ignores provider failure events after stream interruption", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.token",
        chapter_id: "chapter-1",
        token: "夜色如墨",
        position: 1,
      });
      onEvent({
        type: "stream.interrupted",
        chapter_id: "chapter-1",
        reason: "user_quote_revise",
        position: 4,
      });
      onEvent({
        kind: "provider_text_failed",
        job_id: "job-123",
        operation: "draft_chapter",
        message: "provider cancelled late",
      });
    });

    expect(useSessionStore.getState().liveGeneratedText).toBe("夜色如墨");
    expect(useSessionStore.getState().liveGenerationStatus).toBe("interrupted");
    expect(useSessionStore.getState().liveGenerationError).toBeNull();
  });

  it("records V2 stream annotation frames in session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "stream.annotation",
        annotation: {
          id: "ann-1",
          start_char: 0,
          end_char: 4,
          severity: "world_rule",
          agent: "Auditor",
          message: "世界规则被打破",
          suggestion: "补充代价",
        },
      });
    });

    expect(useSessionStore.getState().streamAnnotations).toEqual([
      {
        id: "ann-1",
        start: 0,
        end: 4,
        severity: "world_rule",
        agent: "Auditor",
        message: "世界规则被打破",
        suggestion: "补充代价",
      },
    ]);
  });

  it("records completed provider operation in session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        kind: "provider_text_completed",
        job_id: "job-123",
        operation: "polish",
        text: "润色后的正文",
      });
    });

    expect(useSessionStore.getState().liveGenerationOperation).toBe("polish");
  });

  it("records intervention notifications for page-level refreshes", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "intervention.created",
        intervention_id: "intervention-1",
        novel_id: "novel-1",
        chapter_id: null,
        point: "outline_expansion",
        label: "大纲延展",
        status: "pending",
      });
    });

    expect(useSessionStore.getState().interventionNotificationVersion).toBe(1);
    // Suspense fallback 与 toast 都带 role="status"，按 toast 文本定位。
    const toasts = await screen.findAllByRole("status");
    expect(
      toasts.some((toast) => toast.textContent?.includes("新的人工介入请求")),
    ).toBe(true);
  });

  it("renders the intervention toast with the i18n key in the active language", async () => {
    useSessionStore.setState({
      currentTaskId: "job-123",
      websocketStatus: "idle",
      language: "en",
    });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "intervention.created",
        intervention_id: "intervention-2",
        novel_id: "novel-1",
        chapter_id: null,
        point: "outline_expansion",
        label: "Outline expansion",
        status: "pending",
      });
    });

    const toasts = await screen.findAllByRole("status");
    expect(
      toasts.some((toast) =>
        toast.textContent?.includes("New human intervention request"),
      ),
    ).toBe(true);
  });

  it("clears the live generation buffer via onEventsMissed while streaming", async () => {
    useSessionStore.setState({
      currentTaskId: "job-123",
      websocketStatus: "idle",
      liveGenerationJobId: "job-123",
      liveGenerationOperation: "draft_chapter",
      liveGenerationChapterId: null,
      liveGeneratedText: "重放前已积累的正文",
      liveGenerationSequence: 5,
      liveGenerationStatus: "streaming",
    });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const options = mockedConnectJobEvents.mock.calls[0][2];
    act(() => {
      options?.onEventsMissed?.();
    });

    const state = useSessionStore.getState();
    // ARCH-09：events_missed 后清空正文缓冲与 sequence、保持 jobId 继续流式，
    // 重连后的全量重放（无 chapter_id）可从 sequence 1 重建正文。
    expect(state.liveGeneratedText).toBe("");
    expect(state.liveGenerationSequence).toBe(0);
    expect(state.liveGenerationJobId).toBe("job-123");
    expect(state.liveGenerationStatus).toBe("streaming");
    expect(state.liveGenerationChapterId).toBeNull();
  });

  it("records realtime revision hunk frames in session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "revision.hunk",
        chapter_id: "chapter-1",
        hunk_id: "hunk-1",
        before: "自己还有退路",
        after: "自己已经没有退路",
        status: "created",
        action: null,
      });
    });

    expect(useSessionStore.getState().revisionHunks).toEqual([
      {
        chapterId: "chapter-1",
        hunkId: "hunk-1",
        before: "自己还有退路",
        after: "自己已经没有退路",
        status: "created",
        action: null,
      },
    ]);
  });

  it("records realtime agent status frames in session state", async () => {
    useSessionStore.setState({ currentTaskId: "job-123", websocketStatus: "idle" });

    render(<App />);

    await waitFor(() => {
      expect(mockedConnectJobEvents).toHaveBeenCalled();
    });

    const onEvent = mockedConnectJobEvents.mock.calls[0][1];
    act(() => {
      onEvent({
        type: "agent.status",
        agents: [
          { kind: "Director", status: "working" },
          { kind: "Writer", status: "waiting" },
        ],
      });
    });

    expect(useSessionStore.getState().agentStatuses).toEqual([
      { kind: "Director", status: "working" },
      { kind: "Writer", status: "waiting" },
    ]);
  });

  it("renders the independent character change detail page", async () => {
    // AppShell 挂载时会把路由路径同步回 currentPage（未知路径会重置为 dashboard），
    // 因此先让应用落在 /dashboard，再通过 store action 打开独立详情页。
    window.history.pushState({}, "", "/dashboard");

    render(<App />);

    await screen.findByText("Dashboard page");

    act(() => {
      useSessionStore.getState().openCharacterChangeDetail({
        interventionId: "019f1b5a-0000-7000-8000-000000000003",
        description: '审阅人物库更新建议：{"name":"林越","traits":["沉默"]}',
      });
    });

    expect(await screen.findByRole("heading", { name: "人物变更详情页" })).toBeTruthy();
    expect(screen.getByText("目标人物：林越")).toBeTruthy();
  });

  it("renders the independent master outline branch detail page", async () => {
    window.history.pushState({}, "", "/dashboard");

    render(<App />);

    await screen.findByText("Dashboard page");

    act(() => {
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
    });

    expect(await screen.findByRole("heading", { name: "总纲分支详情页" })).toBeTruthy();
    expect(screen.getByText("分支：主角黑化线")).toBeTruthy();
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

  it("keeps the app shell usable when the active page crashes", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const preventExpectedError = (event: ErrorEvent) => {
      if (event.error instanceof Error && event.error.message === "dashboard exploded") {
        event.preventDefault();
      }
    };
    window.addEventListener("error", preventExpectedError);
    useSessionStore.setState({
      currentPage: "dashboard",
      currentNovelName: "__throw_dashboard__",
      language: "zh",
    });

    try {
      render(<App />);

      expect(await screen.findByRole("button", { name: "新建小说" })).toBeTruthy();
      expect(screen.getByRole("alert").textContent).toContain("当前页面暂时不可用");
    } finally {
      window.removeEventListener("error", preventExpectedError);
      consoleError.mockRestore();
    }
  });

  it("opens the independent world bible page from primary navigation", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/novels") {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                novels: [
                  {
                    novel_id: "00000000-0000-0000-0000-000000000201",
                    title: "Ash Crown",
                    genre: "xuanhuan",
                    status: "drafting",
                  },
                ],
              }),
          });
        }

        if (url.endsWith("/world-bible")) {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                novel_id: "00000000-0000-0000-0000-000000000201",
                settings: [],
                rules: [],
                locations: [],
                timeline: [],
                version: 1,
              }),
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

    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    render(<App />);

    act(() => {
      useSessionStore.getState().setCurrentPage("world-bible");
    });

    expect(await screen.findByRole("heading", { name: "世界观" })).toBeTruthy();
    expect(screen.getByText("世界观编辑器")).toBeTruthy();
  });
});
