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
    });
    expect(MockWebSocket.instances).toHaveLength(1);
    expect(MockWebSocket.instances[0].url).toContain("/api/ws/jobs/job-123?ticket=ticket-123");
    expect(MockWebSocket.instances[0].url).not.toContain("session=");

    connection.disconnect();
  });

  it("reports ticket request errors and skips the socket connection", async () => {
    const onError = vi.fn();
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 401,
        statusText: "Unauthorized",
      }),
    );
    vi.stubGlobal("WebSocket", MockWebSocket);

    connectJobEvents("job-123", vi.fn(), { onError });
    await flushAsyncWork();

    expect(onError).toHaveBeenCalledTimes(1);
    expect(MockWebSocket.instances).toHaveLength(0);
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
});
