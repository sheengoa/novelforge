import { afterEach, describe, expect, it, vi } from "vitest";

import { connectJobEvents, parseJobEvent, parseV2Frame } from "./websocket";

class MockWebSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  static instances: MockWebSocket[] = [];

  readyState = MockWebSocket.CONNECTING;
  listeners = new Map<string, Array<(event?: { data?: unknown }) => void>>();
  sentMessages: string[] = [];

  constructor(public readonly url: string) {
    MockWebSocket.instances.push(this);
  }

  addEventListener(type: string, listener: (event?: { data?: unknown }) => void) {
    const listeners = this.listeners.get(type) ?? [];
    listeners.push(listener);
    this.listeners.set(type, listeners);
  }

  close() {
    this.readyState = 3;
  }

  send(message: string) {
    this.sentMessages.push(message);
  }

  emit(type: string, event?: { data?: unknown }) {
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event);
    }
  }
}

async function flushAsyncWork() {
  await Promise.resolve();
  await Promise.resolve();
}

describe("parseJobEvent", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    window.localStorage.clear();
    MockWebSocket.instances = [];
  });

  it("parses backend job step events without a status field", () => {
    expect(
      parseJobEvent(JSON.stringify({ kind: "job_step_changed", step: "mock_chapter_started" })),
    ).toEqual({
      kind: "job_step_changed",
      step: "mock_chapter_started",
    });
  });

  it("parses backend risk score events", () => {
    expect(
      parseJobEvent(JSON.stringify({ kind: "risk_score_changed", score: 72, action: "pause" })),
    ).toEqual({
      kind: "risk_score_changed",
      score: 72,
      action: "pause",
    });
  });

  it("parses provider text delta and completed events", () => {
    expect(
      parseJobEvent(
        JSON.stringify({
          kind: "provider_text_delta",
          job_id: "job-1",
          operation: "draft_chapter",
          sequence: 2,
          delta: "正文",
        }),
      ),
    ).toEqual({
      kind: "provider_text_delta",
      job_id: "job-1",
      operation: "draft_chapter",
      sequence: 2,
      delta: "正文",
    });

    expect(
      parseJobEvent(
        JSON.stringify({
          kind: "provider_text_completed",
          job_id: "job-1",
          operation: "draft_chapter",
          text: "完整正文",
          finish_reason: "stop",
        }),
      ),
    ).toEqual({
      kind: "provider_text_completed",
      job_id: "job-1",
      operation: "draft_chapter",
      text: "完整正文",
      finish_reason: "stop",
    });
  });

  it("parses events_missed frame for lagged broadcast resync", () => {
    expect(parseJobEvent(JSON.stringify({ kind: "events_missed" }))).toEqual({
      kind: "events_missed",
    });
  });

  it("ignores malformed and unknown messages", () => {
    expect(parseJobEvent("not json")).toBeNull();
    expect(parseJobEvent(JSON.stringify({ kind: "job_step_changed" }))).toBeNull();
    expect(parseJobEvent(JSON.stringify({ kind: "unknown", score: 1 }))).toBeNull();
  });
});

describe("parseV2Frame", () => {
  it("parses stream tokens and agent status frames", () => {
    expect(
      parseV2Frame(
        JSON.stringify({
          type: "stream.token",
          chapter_id: "chapter-1",
          token: "夜色",
          position: 2,
        }),
      ),
    ).toEqual({
      type: "stream.token",
      chapter_id: "chapter-1",
      token: "夜色",
      position: 2,
    });

    expect(
      parseV2Frame(
        JSON.stringify({
          type: "agent.status",
          agents: [{ kind: "Writer", status: "working" }],
        }),
      ),
    ).toEqual({
      type: "agent.status",
      agents: [{ kind: "Writer", status: "working" }],
    });
  });

  it("parses chat messages with quote ranges", () => {
    expect(
      parseV2Frame(
        JSON.stringify({
          type: "chat.message",
          id: "msg-1",
          text: "改得更燃一些",
          quote: {
            chapter_id: "chapter-1",
            start_char: 0,
            end_char: 4,
            text: "夜色如墨",
          },
          command: null,
          timestamp: "2026-07-01T00:00:00Z",
        }),
      ),
    ).toEqual({
      type: "chat.message",
      id: "msg-1",
      text: "改得更燃一些",
      quote: {
        chapter_id: "chapter-1",
        start_char: 0,
        end_char: 4,
        text: "夜色如墨",
      },
      command: null,
      timestamp: "2026-07-01T00:00:00Z",
    });
  });

  it("parses intervention created notifications", () => {
    expect(
      parseV2Frame(
        JSON.stringify({
          type: "intervention.created",
          intervention_id: "intervention-1",
          novel_id: "novel-1",
          chapter_id: "chapter-1",
          point: "deviation_review",
          label: "反向校验偏差",
          status: "pending",
        }),
      ),
    ).toEqual({
      type: "intervention.created",
      intervention_id: "intervention-1",
      novel_id: "novel-1",
      chapter_id: "chapter-1",
      point: "deviation_review",
      label: "反向校验偏差",
      status: "pending",
    });
  });

  it("parses revision hunk frames", () => {
    expect(
      parseV2Frame(
        JSON.stringify({
          type: "revision.hunk",
          chapter_id: "chapter-1",
          hunk_id: "hunk-1",
          before: "自己还有退路",
          after: "自己已经没有退路",
          status: "created",
          action: null,
        }),
      ),
    ).toEqual({
      type: "revision.hunk",
      chapter_id: "chapter-1",
      hunk_id: "hunk-1",
      before: "自己还有退路",
      after: "自己已经没有退路",
      status: "created",
      action: null,
    });
  });
});

describe("connectJobEvents", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    window.localStorage.clear();
    MockWebSocket.instances = [];
  });

  it("requests a ticket and connects without leaking the session token in the URL", async () => {
    window.localStorage.setItem("novelforge.sessionToken", "rotated-token");
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      status: 201,
      statusText: "Created",
      json: () => Promise.resolve({ ticket: "ticket-123" }),
    });
    vi.stubGlobal("fetch", fetchMock);
    vi.stubGlobal("WebSocket", MockWebSocket);

    const connection = connectJobEvents("job-123", vi.fn());
    await flushAsyncWork();

    expect(fetchMock).toHaveBeenCalledWith("/api/ws/jobs/job-123/ticket", {
      method: "POST",
      headers: {
        Accept: "application/json",
        "x-novelforge-session": "rotated-token",
      },
      // BIZ-12：ticket 请求必须携带 30s 超时信号，不得无超时挂起。
      signal: expect.anything(),
    });
    expect(MockWebSocket.instances).toHaveLength(1);
    expect(MockWebSocket.instances[0].url).toContain("/api/ws/jobs/job-123?ticket=ticket-123");
    expect(MockWebSocket.instances[0].url).not.toContain("session=");

    connection.disconnect();
  });

  it("reports ticket request errors and schedules a reconnect via onStatus", async () => {
    const statuses: Array<"connecting" | "connected" | "reconnecting" | "closed"> = [];
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 401,
        statusText: "Unauthorized",
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);

    const connection = connectJobEvents("job-123", vi.fn(), {
      onStatus: (status) => statuses.push(status),
    });
    await flushAsyncWork();

    expect(statuses).toEqual(["connecting", "reconnecting"]);
    expect(MockWebSocket.instances).toHaveLength(0);

    connection.disconnect();
    expect(statuses).toEqual(["connecting", "reconnecting", "closed"]);
  });

  it("schedules a reconnect when the ticket request throws (e.g. timeout abort)", async () => {
    const statuses: Array<"connecting" | "connected" | "reconnecting" | "closed"> = [];
    vi.useFakeTimers();
    try {
      // BIZ-12：fetch 异常（超时 abort、网络不可达）与 HTTP 失败同等对待，
      // 进入既有退避重连状态机，而不是让 connecting 永久卡死。
      vi.stubGlobal(
        "fetch",
        vi.fn().mockRejectedValue(new Error("signal is aborted without reason")),
      );
      vi.stubGlobal("WebSocket", MockWebSocket);

      const connection = connectJobEvents("job-123", vi.fn(), {
        onStatus: (status) => statuses.push(status),
      });
      await vi.advanceTimersByTimeAsync(0);

      expect(statuses).toEqual(["connecting", "reconnecting"]);
      expect(MockWebSocket.instances).toHaveLength(0);

      // 1s 退避后重新发起 ticket 请求（仍然失败，继续退避，不抛出未捕获异常）。
      await vi.advanceTimersByTimeAsync(1_000);
      expect(statuses).toEqual(["connecting", "reconnecting", "reconnecting"]);
      expect(MockWebSocket.instances).toHaveLength(0);

      connection.disconnect();
      expect(statuses[statuses.length - 1]).toBe("closed");
    } finally {
      vi.useRealTimers();
    }
  });

  it("passes a 30s timeout signal to the ticket request when AbortSignal.timeout exists", async () => {
    const timeoutSignal = new AbortController().signal;
    const timeoutSpy = vi.fn(() => timeoutSignal);
    vi.stubGlobal("AbortSignal", { timeout: timeoutSpy });
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      status: 201,
      statusText: "Created",
      json: () => Promise.resolve({ ticket: "ticket-123" }),
    });
    vi.stubGlobal("fetch", fetchMock);
    vi.stubGlobal("WebSocket", MockWebSocket);

    const connection = connectJobEvents("job-123", vi.fn());
    await flushAsyncWork();

    // BIZ-12：AbortSignal.timeout 可用时必须挂 30s 超时信号。
    expect(timeoutSpy).toHaveBeenCalledWith(30_000);
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/ws/jobs/job-123/ticket",
      expect.objectContaining({ signal: timeoutSignal }),
    );

    connection.disconnect();
  });

  it("closes an opened socket during cleanup", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: "ticket-123" }),
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);

    const connection = connectJobEvents("job-123", vi.fn());
    await flushAsyncWork();

    const [socket] = MockWebSocket.instances;
    socket.readyState = MockWebSocket.OPEN;

    connection.disconnect();

    expect(socket.readyState).toBe(3);
  });

  it("delivers parsed V2 stream interruption frames", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: "ticket-123" }),
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);
    const onEvent = vi.fn();

    const connection = connectJobEvents("job-123", onEvent);
    await flushAsyncWork();

    MockWebSocket.instances[0].emit("message", {
      data: JSON.stringify({
        type: "stream.interrupted",
        chapter_id: "chapter-1",
        reason: "引用修改触发返修",
        position: 12,
      }),
    });

    expect(onEvent).toHaveBeenCalledWith({
      type: "stream.interrupted",
      chapter_id: "chapter-1",
      reason: "引用修改触发返修",
      position: 12,
    });

    connection.disconnect();
  });

  it("delivers parsed intervention notifications", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: "ticket-123" }),
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);
    const onEvent = vi.fn();

    const connection = connectJobEvents("job-123", onEvent);
    await flushAsyncWork();

    MockWebSocket.instances[0].emit("message", {
      data: JSON.stringify({
        type: "intervention.created",
        intervention_id: "intervention-1",
        novel_id: "novel-1",
        chapter_id: null,
        point: "outline_expansion",
        label: "大纲延展",
        status: "pending",
      }),
    });

    expect(onEvent).toHaveBeenCalledWith({
      type: "intervention.created",
      intervention_id: "intervention-1",
      novel_id: "novel-1",
      chapter_id: null,
      point: "outline_expansion",
      label: "大纲延展",
      status: "pending",
    });

    connection.disconnect();
  });

  it("resyncs by closing and reconnecting after an events_missed frame", async () => {
    vi.useFakeTimers();
    try {
      const fetchMock = vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: `ticket-${fetchMock.mock.calls.length}` }),
      });
      vi.stubGlobal("fetch", fetchMock);
      vi.stubGlobal("WebSocket", MockWebSocket);
      const onEvent = vi.fn();
      // 记录回调触发时刻的 readyState，验证 onEventsMissed 先于 close 调用。
      const onEventsMissedReadyStates: number[] = [];
      const onEventsMissed = vi.fn(() => {
        onEventsMissedReadyStates.push(MockWebSocket.instances[0].readyState);
      });

      const connection = connectJobEvents("job-123", onEvent, { onEventsMissed });
      await vi.advanceTimersByTimeAsync(0);

      const socket = MockWebSocket.instances[0];
      socket.readyState = MockWebSocket.OPEN;
      socket.emit("open");

      // ARCH-09：events_missed 不转发给 onEvent，而是先通知应用层（清空流式
      // 缓冲），再主动断开走既有重连路径；重连后服务端全量重放事件历史，
      // 完成"重新拉快照"补偿。
      socket.emit("message", {
        data: JSON.stringify({ kind: "events_missed" }),
      });

      expect(onEvent).not.toHaveBeenCalled();
      expect(onEventsMissed).toHaveBeenCalledTimes(1);
      expect(onEventsMissedReadyStates).toEqual([MockWebSocket.OPEN]);
      expect(socket.readyState).toBe(3);

      socket.emit("close");
      await vi.advanceTimersByTimeAsync(1_000);

      expect(MockWebSocket.instances).toHaveLength(2);
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(MockWebSocket.instances[1].url).toContain("ticket=ticket-2");

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends V2 chat frames over the opened job socket", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: "ticket-123" }),
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);

    const connection = connectJobEvents("job-123", vi.fn());
    await flushAsyncWork();

    const [socket] = MockWebSocket.instances;
    socket.readyState = MockWebSocket.OPEN;

    expect(
      connection.sendFrame({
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

    expect(socket.sentMessages).toEqual([
      JSON.stringify({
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
    ]);

    connection.disconnect();
  });

  it("reconnects with exponential backoff and a fresh ticket after an unexpected close", async () => {
    vi.useFakeTimers();
    try {
      const fetchMock = vi.fn().mockResolvedValue({
        ok: true,
        status: 201,
        statusText: "Created",
        json: () => Promise.resolve({ ticket: `ticket-${fetchMock.mock.calls.length}` }),
      });
      vi.stubGlobal("fetch", fetchMock);
      vi.stubGlobal("WebSocket", MockWebSocket);
      const statuses: string[] = [];

      const connection = connectJobEvents("job-123", vi.fn(), {
        onStatus: (status) => statuses.push(status),
      });
      await vi.advanceTimersByTimeAsync(0);

      expect(MockWebSocket.instances).toHaveLength(1);
      expect(statuses).toEqual(["connecting"]);

      // 首次意外断开后按 1s 退避重连，并重新请求 ticket。
      MockWebSocket.instances[0].emit("close");
      await vi.advanceTimersByTimeAsync(1_000);

      expect(MockWebSocket.instances).toHaveLength(2);
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(MockWebSocket.instances[1].url).toContain("ticket=ticket-2");
      expect(statuses).toContain("reconnecting");

      // 第二次断开后按 2s 退避。
      MockWebSocket.instances[1].emit("close");
      await vi.advanceTimersByTimeAsync(1_000);
      expect(MockWebSocket.instances).toHaveLength(2);
      await vi.advanceTimersByTimeAsync(1_000);
      expect(MockWebSocket.instances).toHaveLength(3);

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends a heartbeat ping frame every 25s while the socket stays open", async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal(
        "fetch",
        vi.fn().mockResolvedValue({
          ok: true,
          status: 201,
          statusText: "Created",
          json: () => Promise.resolve({ ticket: "ticket-123" }),
        }),
      );
      vi.stubGlobal("WebSocket", MockWebSocket);

      const connection = connectJobEvents("job-123", vi.fn());
      await vi.advanceTimersByTimeAsync(0);

      const socket = MockWebSocket.instances[0];
      socket.readyState = MockWebSocket.OPEN;
      socket.emit("open");
      await vi.advanceTimersByTimeAsync(25_000);
      expect(socket.sentMessages).toEqual([JSON.stringify({ type: "ping" })]);

      await vi.advanceTimersByTimeAsync(25_000);
      expect(socket.sentMessages).toEqual([
        JSON.stringify({ type: "ping" }),
        JSON.stringify({ type: "ping" }),
      ]);

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });

  it("disconnects an idle socket after 60s without inbound frames and reconnects", async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal(
        "fetch",
        vi.fn().mockResolvedValue({
          ok: true,
          status: 201,
          statusText: "Created",
          json: () => Promise.resolve({ ticket: "ticket-123" }),
        }),
      );
      vi.stubGlobal("WebSocket", MockWebSocket);

      const connection = connectJobEvents("job-123", vi.fn());
      await vi.advanceTimersByTimeAsync(0);

      const socket = MockWebSocket.instances[0];
      socket.readyState = MockWebSocket.OPEN;
      socket.emit("open");

      // 心跳是上行帧，不重置空闲计时：60s 无任何下行后主动断开。
      await vi.advanceTimersByTimeAsync(60_000);
      expect(socket.readyState).toBe(3);

      socket.emit("close");
      await vi.advanceTimersByTimeAsync(1_000);
      expect(MockWebSocket.instances).toHaveLength(2);

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps the connection alive while inbound frames keep arriving", async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal(
        "fetch",
        vi.fn().mockResolvedValue({
          ok: true,
          status: 201,
          statusText: "Created",
          json: () => Promise.resolve({ ticket: "ticket-123" }),
        }),
      );
      vi.stubGlobal("WebSocket", MockWebSocket);

      const connection = connectJobEvents("job-123", vi.fn());
      await vi.advanceTimersByTimeAsync(0);

      const socket = MockWebSocket.instances[0];
      socket.readyState = MockWebSocket.OPEN;
      socket.emit("open");

      socket.emit("message", {
        data: JSON.stringify({ kind: "job_step_changed", step: "job_started" }),
      });
      await vi.advanceTimersByTimeAsync(45_000);
      socket.emit("message", {
        data: JSON.stringify({ kind: "job_step_changed", step: "stage_progress" }),
      });
      await vi.advanceTimersByTimeAsync(45_000);

      // 每次下行都重置 60s 空闲看门狗，连接不应被断开。
      expect(socket.readyState).toBe(MockWebSocket.OPEN);
      expect(MockWebSocket.instances).toHaveLength(1);

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops reconnecting after a terminal job event", async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal(
        "fetch",
        vi.fn().mockResolvedValue({
          ok: true,
          status: 201,
          statusText: "Created",
          json: () => Promise.resolve({ ticket: "ticket-123" }),
        }),
      );
      vi.stubGlobal("WebSocket", MockWebSocket);

      const connection = connectJobEvents("job-123", vi.fn());
      await vi.advanceTimersByTimeAsync(0);

      const socket = MockWebSocket.instances[0];
      socket.readyState = MockWebSocket.OPEN;
      socket.emit("message", {
        data: JSON.stringify({ kind: "job_step_changed", step: "job_completed" }),
      });

      // 作业终态后服务端不再下发事件，客户端主动关闭且不进入重连循环。
      expect(socket.readyState).toBe(3);
      socket.emit("close");
      await vi.advanceTimersByTimeAsync(60_000);
      expect(MockWebSocket.instances).toHaveLength(1);

      connection.disconnect();
    } finally {
      vi.useRealTimers();
    }
  });
});
