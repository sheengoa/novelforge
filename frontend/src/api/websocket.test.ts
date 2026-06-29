import { afterEach, describe, expect, it, vi } from "vitest";

import { connectJobEvents, parseJobEvent } from "./websocket";

class MockWebSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  static instances: MockWebSocket[] = [];

  readyState = MockWebSocket.CONNECTING;
  listeners = new Map<string, Array<(event?: { data?: unknown }) => void>>();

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

    const disconnect = connectJobEvents("job-123", vi.fn());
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

    disconnect();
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

    const disconnect = connectJobEvents("job-123", vi.fn());
    await flushAsyncWork();

    const [socket] = MockWebSocket.instances;
    socket.readyState = MockWebSocket.OPEN;

    disconnect();

    expect(socket.readyState).toBe(3);
  });
});
